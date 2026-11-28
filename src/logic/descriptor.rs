//! Descripteurs d'exécutable (`<targets>` / `<services>`), port de `descriptor.cpp`
//! et de `descriptorScanFile`.

use super::tdsx::{self, ExecutableMetadata, SERVICES_THAT_MATTER};
use super::xml;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetTitle {
    pub tid: u64,
    pub mediatype: u8,
}

#[derive(Clone, Debug)]
pub struct ServiceRequest {
    pub name: String,
    pub priority: i32,
}

#[derive(Clone, Debug)]
pub struct Descriptor {
    pub target_titles: Vec<TargetTitle>,
    pub requested_services: Vec<ServiceRequest>,
    pub select_target_process: bool,
    pub autodetect_services: bool,
    pub executable_metadata: ExecutableMetadata,
}

impl Default for Descriptor {
    fn default() -> Self {
        Self {
            target_titles: Vec::new(),
            requested_services: Vec::new(),
            select_target_process: false,
            autodetect_services: true,
            executable_metadata: ExecutableMetadata::default(),
        }
    }
}

/// `strtoull(s, NULL, 16)` : lit le préfixe hexadécimal valide.
fn parse_hex_prefix(s: &str) -> u64 {
    let s = s.trim_start();
    let s = s
        .strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
        .unwrap_or(s);
    let digits: String = s.chars().take_while(char::is_ascii_hexdigit).collect();
    u64::from_str_radix(&digits, 16).unwrap_or(0)
}

impl Descriptor {
    pub fn load_str(&mut self, src: &str) {
        let Some(doc) = xml::parse(src) else { return };

        if let Some(targets) = doc.child("targets") {
            self.select_target_process = targets.attr_bool("selectable").unwrap_or(false);
            self.target_titles = targets
                .children_named("title")
                .map(|t| TargetTitle {
                    tid: parse_hex_prefix(t.text().unwrap_or("")),
                    mediatype: t.attr_int("mediatype").unwrap_or(1) as u8,
                })
                .collect();
        }

        if let Some(services) = doc.child("services") {
            self.autodetect_services = services.attr_bool("autodetect").unwrap_or(true);
            self.requested_services = services
                .children_named("request")
                .map(|r| ServiceRequest {
                    name: r.text().unwrap_or("").chars().take(8).collect(),
                    priority: r.attr_int("priority").unwrap_or(1),
                })
                .collect();
        }
    }

    pub fn load(&mut self, path: &str) {
        if let Ok(bytes) = std::fs::read(path) {
            self.load_str(&String::from_utf8_lossy(&bytes));
        }
    }

    /// Port de `descriptorScanFile` : tailles de sections + services.
    pub fn scan_file(&mut self, path: &str) {
        let em = &mut self.executable_metadata;
        if !em.scanned {
            if let Ok(mut f) = std::fs::File::open(path) {
                if let Some(found) = tdsx::scan(&mut f, self.autodetect_services) {
                    *em = found;
                }
            }
        }
        if !self.autodetect_services {
            for req in &self.requested_services {
                if let Some(j) = SERVICES_THAT_MATTER.iter().position(|s| *s == req.name) {
                    // En C le champ est un `bool` : toute priorité non nulle vaut 1
                    em.services[j] = (req.priority != 0) as u8;
                }
            }
            em.scanned = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_descriptor() {
        let mut d = Descriptor::default();
        d.load_str(
            r#"<targets selectable="true"><title mediatype="2">0004000000030800</title><title>00040000000ABC00</title></targets>
               <services autodetect="false"><request priority="2">soc:U</request><request>http:C</request></services>"#,
        );
        assert!(d.select_target_process);
        assert_eq!(
            d.target_titles,
            [
                TargetTitle {
                    tid: 0x0004000000030800,
                    mediatype: 2
                },
                TargetTitle {
                    tid: 0x00040000000ABC00,
                    mediatype: 1
                },
            ]
        );
        assert!(!d.autodetect_services);
        d.scan_file("/nonexistent");
        assert_eq!(d.executable_metadata.services, [1, 0, 0, 0, 1]);
        assert!(d.executable_metadata.scanned);
    }
}
