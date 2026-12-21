//! Netloader (réception via 3dslink) et netsender (envoi vers une autre 3DS),
//! port de `network.c`, `ui/netloader.c` et `ui/netsender.c`.

use std::io::{self, BufWriter, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::launch;
use super::soc::Soc;
use super::ui::UiState;
use super::worker::Ctx;
use crate::logic::args::ArgData;
use crate::logic::cfmt;
use crate::logic::lang::{self, StrId};
use crate::logic::menu::{EntryType, MenuEntry};
use crate::logic::netproto::{self, NetError, NetResult, PING, PONG, PORT};
use crate::logic::path;

const FRAME: Duration = Duration::from_micros(16_667);
/// Abandon si le pair n'envoie ni ne reçoit plus rien pendant ce délai.
const IDLE_TIMEOUT: Duration = Duration::from_secs(30);

/// État partagé entre le worker et l'interface.
#[derive(Default)]
pub struct NetState {
    pub want_exit: AtomicBool,
    /// IP locale (ordre réseau, 0 si hors ligne), relevée par le worker :
    /// l'interface ne doit pas appeler `soc:U` elle-même (voir [`NbStream`]).
    pub host_ip: AtomicU32,
    /// Connexion de données établie (barre de progression).
    pub connected: AtomicBool,
    pub filelen: AtomicUsize,
    pub filetotal: AtomicUsize,
    /// Netsender : recherche terminée.
    pub done_searching: AtomicBool,
    /// Netsender : saisie d'IP demandée à l'interface.
    pub prompt_ip: AtomicBool,
    pub ip_reply: Mutex<Option<Sender<Option<Ipv4Addr>>>>,
}

impl NetState {
    fn reset(&self) {
        self.want_exit.store(false, SeqCst);
        self.host_ip.store(0, SeqCst);
        self.connected.store(false, SeqCst);
        self.filelen.store(0, SeqCst);
        self.filetotal.store(0, SeqCst);
        self.done_searching.store(false, SeqCst);
        self.prompt_ip.store(false, SeqCst);
    }

    fn exiting(&self) -> bool {
        self.want_exit.load(SeqCst)
    }

    fn refresh_host_ip(&self) {
        self.host_ip.store(host_ip(), SeqCst);
    }

    /// Demande l'arrêt (bouton B ou fermeture du menu).
    pub fn cancel(&self) {
        self.want_exit.store(true, SeqCst);
        if let Some(tx) = self.ip_reply.lock().unwrap().take() {
            let _ = tx.send(None);
        }
    }
}

fn would_block(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::WouldBlock
        || matches!(e.raw_os_error(), Some(c) if c == libc::EWOULDBLOCK || c == -libc::EWOULDBLOCK || c == libc::EAGAIN)
}

fn net_down(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(c) if c == libc::ENETDOWN || c == -libc::ENETDOWN)
}

/// Connexion TCP utilisée en non bloquant.
///
/// Tous les threads partagent la même session `soc:U`, qui traite une requête
/// à la fois : un `recv` bloquant gèle tout autre appel socket (interface,
/// curl) jusqu'à l'arrivée de données. De plus `SO_RCVTIMEO` n'est pas géré
/// par la 3DS, donc un pair muet bloquait le worker pour toujours. On attend
/// donc nous-mêmes, avec délai d'inactivité et annulation.
struct NbStream<'a> {
    s: TcpStream,
    sh: &'a NetState,
}

impl<'a> NbStream<'a> {
    fn new(s: TcpStream, sh: &'a NetState) -> io::Result<Self> {
        s.set_nonblocking(true)?;
        Ok(Self { s, sh })
    }

    fn retry<T>(&mut self, mut f: impl FnMut(&mut TcpStream) -> io::Result<T>) -> io::Result<T> {
        let deadline = Instant::now() + IDLE_TIMEOUT;
        loop {
            match f(&mut self.s) {
                Err(e) if would_block(&e) || e.kind() == io::ErrorKind::Interrupted => {}
                r => return r,
            }
            // Pas `Interrupted` : `read_exact`/`write_all` le réessaieraient
            if self.sh.exiting() {
                return Err(io::Error::other("cancelled"));
            }
            if Instant::now() >= deadline {
                return Err(io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

impl Read for NbStream<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.retry(|s| s.read(&mut *buf))
    }
}

impl Write for NbStream<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.retry(|s| s.write(buf))
    }
    fn flush(&mut self) -> io::Result<()> {
        self.s.flush()
    }
}

/// Erreur réseau : quitte l'état réseau puis affiche l'erreur (port de `networkError`).
fn post_error(ctx: &Ctx, state: UiState, title: StrId, e: NetError) {
    let lang = ctx.shared.lang;
    ctx.post(move |app| {
        if app.ui.current() == state {
            app.ui.exit_state();
        }
        let msg = cfmt::format(
            lang::get(lang, StrId::NetworkError),
            &[e.step.into(), e.code.into()],
        );
        app.error_screen(lang::get(lang, title).to_string(), msg);
    });
}

// --- Netloader ---------------------------------------------------------------

pub fn netloader_task(ctx: &Ctx) {
    let sh = &ctx.shared.netloader;
    let lang = ctx.shared.lang;
    sh.reset();

    let Some(soc) = Soc::acquire() else {
        ctx.post(move |app| {
            app.error_screen(
                lang::get(lang, StrId::NetLoader).to_string(),
                lang::get(lang, StrId::NetLoaderUnavailable).to_string(),
            )
        });
        return;
    };
    sh.refresh_host_ip();
    ctx.post(|app| app.ui.enter_state(UiState::NetLoader));

    let result = receive(sh);
    sh.connected.store(false, SeqCst);
    drop(soc);

    match result {
        Ok(Some(me)) => {
            ctx.post(|app| app.ui.exit_state());
            launch::launch_menu_entry(ctx, me);
        }
        Ok(None) => ctx.post(|app| app.ui.exit_state()),
        Err(e) => post_error(ctx, UiState::NetLoader, StrId::NetLoader, e),
    }
}

/// Attend 3dslink, reçoit le fichier ; `Ok(None)` si annulé.
fn receive(sh: &NetState) -> NetResult<Option<MenuEntry>> {
    let any = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, PORT);

    // Socket UDP pour répondre aux pings de découverte (réessaie tant que le Wi-Fi n'est pas prêt)
    let udp = loop {
        match UdpSocket::bind(any) {
            Ok(s) => break s,
            Err(e) if net_down(&e) => {
                sh.refresh_host_ip();
                std::thread::sleep(FRAME);
                if sh.exiting() {
                    return Ok(None);
                }
            }
            Err(e) => return Err(NetError::io("udp socket", &e)),
        }
    };
    udp.set_nonblocking(true)
        .map_err(|e| NetError::io("listen fcntl", &e))?;

    let listener = TcpListener::bind(any).map_err(|e| NetError::io("bind", &e))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| NetError::io("listen fcntl", &e))?;

    let (stream, remote) = loop {
        if sh.exiting() {
            return Ok(None);
        }
        sh.refresh_host_ip();
        let mut buf = [0u8; 256];
        if let Ok((n, SocketAddr::V4(mut from))) = udp.recv_from(&mut buf) {
            if buf[..n].starts_with(PING) {
                from.set_port(PORT);
                let _ = udp.send_to(PONG, from);
            }
        }
        match listener.accept() {
            Ok(c) => break c,
            Err(e) if would_block(&e) => {}
            Err(e) => return Err(NetError::io("accept", &e)),
        }
        std::thread::sleep(FRAME);
    };
    drop(listener);
    drop(udp);
    sh.connected.store(true, SeqCst);
    let mut stream = NbStream::new(stream, sh).map_err(|e| NetError::io("data fcntl", &e))?;

    let namelen = netproto::read_u32(&mut stream, "namelen")? as usize;
    if namelen == 0 || namelen > 255 {
        return Err(NetError::new("namelen", namelen as i32));
    }
    let mut name = vec![0u8; namelen];
    stream
        .read_exact(&mut name)
        .map_err(|e| NetError::io("name", &e))?;
    let name = String::from_utf8_lossy(&name).into_owned();
    let filelen = netproto::read_u32(&mut stream, "filelen")? as usize;
    sh.filelen.store(filelen, SeqCst);

    let path = match netproto::sanitize_name(&name) {
        Some(n) => format!("sdmc:/3ds/{n}"),
        None => {
            let _ = stream.write_all(&(-1i32).to_le_bytes());
            return Err(NetError::new("name", -1));
        }
    };
    let file = std::fs::File::create(&path);
    let response: i32 = if file.is_ok() { 0 } else { -1 };
    let _ = stream.write_all(&response.to_le_bytes());
    let file = file.map_err(|e| NetError::io("fopen", &e))?;

    let mut out = BufWriter::with_capacity(64 * 1024, file);
    netproto::receive_and_decompress(&mut stream, &mut out, |t| sh.filetotal.store(t, SeqCst))?;
    drop(out);
    let _ = stream.write_all(&0i32.to_le_bytes());

    let mut me = MenuEntry::new(EntryType::File, path);
    me.args = ArgData::new();
    if let Ok(cmdlen) = netproto::read_u32(&mut stream, "cmdlen") {
        if cmdlen as usize <= 64 * 1024 {
            let mut cmd = vec![0u8; cmdlen as usize];
            if stream.read_exact(&mut cmd).is_ok() {
                me.args.add_nul_separated(&cmd);
            }
        }
    }
    if let SocketAddr::V4(r) = remote {
        if !r.ip().is_unspecified() {
            me.args.add_str(&netproto::netlinked_arg(*r.ip()));
        }
    }
    Ok(Some(me))
}

// --- Netsender ---------------------------------------------------------------

pub fn netsender_task(ctx: &Ctx, me: MenuEntry) {
    let sh = &ctx.shared.netsender;
    let lang = ctx.shared.lang;
    sh.reset();

    let Some(soc) = Soc::acquire() else {
        ctx.post(move |app| {
            app.error_screen(
                lang::get(lang, StrId::NetSender).to_string(),
                lang::get(lang, StrId::NetSenderUnavailable).to_string(),
            )
        });
        return;
    };
    sh.refresh_host_ip();
    ctx.post(|app| app.ui.enter_state(UiState::NetSender));

    let result = send(sh, &me);
    sh.connected.store(false, SeqCst);
    drop(soc);

    match result {
        Ok(()) => ctx.post(|app| app.ui.exit_state()),
        Err(e) => post_error(ctx, UiState::NetSender, StrId::NetSender, e),
    }
}

/// Cherche une 3DS en écoute par broadcast UDP (port de `find3DS`).
fn find_3ds(sh: &NetState, retries: u32) -> NetResult<Option<Ipv4Addr>> {
    let bcast = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0))
        .map_err(|e| NetError::io("broadcast socket", &e))?;
    let _ = bcast.set_broadcast(true);
    let recv = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, PORT))
        .map_err(|e| NetError::io("bind receive socket", &e))?;
    let _ = recv.set_nonblocking(true);

    let mut next = Instant::now();
    let mut left = retries;
    let mut buf = [0u8; 256];
    while left > 0 {
        if sh.exiting() {
            break;
        }
        let now = Instant::now();
        if now >= next {
            bcast
                .send_to(PING, SocketAddrV4::new(Ipv4Addr::BROADCAST, PORT))
                .map_err(|e| NetError::io("sendto", &e))?;
            next = now + Duration::from_millis(150);
            left -= 1;
        }
        if let Ok((n, SocketAddr::V4(from))) = recv.recv_from(&mut buf) {
            if buf[..n].starts_with(PONG) {
                return Ok(Some(*from.ip()));
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    Ok(None)
}

fn send(sh: &NetState, me: &MenuEntry) -> NetResult<()> {
    let found = find_3ds(sh, 10)?;
    if sh.exiting() {
        return Ok(());
    }
    sh.done_searching.store(true, SeqCst);

    let addr = match found {
        Some(a) => a,
        None => {
            // Aucune réponse : l'interface demande l'IP au clavier
            let (tx, rx) = channel();
            *sh.ip_reply.lock().unwrap() = Some(tx);
            sh.prompt_ip.store(true, SeqCst);
            match rx.recv() {
                Ok(Some(a)) => a,
                _ => return Ok(()),
            }
        }
    };
    if sh.exiting() {
        return Ok(());
    }

    let name = path::basename(&me.path).to_string();
    let mut file = std::fs::File::open(&me.path).map_err(|e| NetError::io("fopen", &e))?;
    let len = file.metadata().map(|m| m.len() as usize).unwrap_or(0);
    sh.filelen.store(len, SeqCst);

    let s = TcpStream::connect(SocketAddrV4::new(addr, PORT))
        .map_err(|e| NetError::io("connect", &e))?;
    let mut s = NbStream::new(s, sh).map_err(|e| NetError::io("connect fcntl", &e))?;
    sh.connected.store(true, SeqCst);
    netproto::write_u32(&mut s, name.len() as u32, "filenameLen")?;
    s.write_all(name.as_bytes())
        .map_err(|e| NetError::io("filename", &e))?;
    netproto::write_u32(&mut s, len as u32, "filelen")?;

    let response = netproto::read_u32(&mut s, "response")? as i32;
    match response {
        0 => {}
        -1 => return Err(NetError::new("create file", 0)),
        -2 => return Err(NetError::new("no space", 0)),
        -3 => return Err(NetError::new("no memory", 0)),
        r => return Err(NetError::new("response:", r)),
    }

    netproto::compress_and_send(&mut file, &mut s, |n| sh.filetotal.store(n, SeqCst))?;
    if netproto::read_u32(&mut s, "response").is_err() {
        return Ok(());
    }
    s.write_all(&netproto::sender_cmdline(&name))
        .map_err(|e| NetError::io("cmdbuf", &e))?;
    Ok(())
}

/// IP locale (0 si hors ligne), en ordre réseau.
pub fn host_ip() -> u32 {
    unsafe { super::sys::gethostid() as u32 }
}

// --- Saisie de l'IP (thread principal) --------------------------------------------

static INVALID_IP_MSG: std::sync::OnceLock<std::ffi::CString> = std::sync::OnceLock::new();

unsafe extern "C" fn ip_filter(
    _user: *mut core::ffi::c_void,
    msg: *mut *const core::ffi::c_char,
    text: *const core::ffi::c_char,
    len: usize,
) -> ctru_sys::SwkbdCallbackResult {
    let s = core::slice::from_raw_parts(text.cast::<u8>(), len);
    let valid = std::str::from_utf8(s)
        .ok()
        .and_then(netproto::parse_ip)
        .is_some();
    if valid {
        return ctru_sys::SWKBD_CALLBACK_OK;
    }
    if let Some(m) = INVALID_IP_MSG.get() {
        *msg = m.as_ptr();
    }
    ctru_sys::SWKBD_CALLBACK_CONTINUE
}

/// Affiche le clavier numérique ; `None` si annulé.
pub fn ask_ip(lang: usize) -> Option<Ipv4Addr> {
    INVALID_IP_MSG.get_or_init(|| {
        std::ffi::CString::new(lang::get(lang, StrId::NetSenderInvalidIp)).unwrap_or_default()
    });
    unsafe {
        let mut kb: ctru_sys::SwkbdState = core::mem::zeroed();
        ctru_sys::swkbdInit(&mut kb, ctru_sys::SWKBD_TYPE_NUMPAD, 2, 15);
        ctru_sys::swkbdSetNumpadKeys(&mut kb, '.' as i32, 0);
        ctru_sys::swkbdSetFeatures(
            &mut kb,
            (ctru_sys::SWKBD_DARKEN_TOP_SCREEN | ctru_sys::SWKBD_FIXED_WIDTH) as u32,
        );
        ctru_sys::swkbdSetValidation(&mut kb, ctru_sys::SWKBD_NOTEMPTY, 0, 0);
        ctru_sys::swkbdSetInitialText(&mut kb, c"000.000.000.000".as_ptr());
        ctru_sys::swkbdSetFilterCallback(&mut kb, Some(ip_filter), core::ptr::null_mut());
        let mut buf = [0 as core::ffi::c_char; 16];
        let button = ctru_sys::swkbdInputText(&mut kb, buf.as_mut_ptr(), buf.len());
        if button == ctru_sys::SWKBD_BUTTON_LEFT {
            return None;
        }
        let text = core::ffi::CStr::from_ptr(buf.as_ptr()).to_string_lossy();
        netproto::parse_ip(&text)
    }
}
