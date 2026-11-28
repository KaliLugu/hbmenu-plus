# Enveloppe autour de cargo-3ds : compile puis copie les artefacts à la racine.
#   make            -> build release + copie
#   make debug      -> build debug + copie
#   make run        -> build release + envoi 3dslink (netloader : touche Y dans le hbmenu)
#   make boot       -> build release + copie en boot.3dsx (à mettre à la racine de la SD)
#   make test       -> tests de la logique portable, sur PC
#   make clean      -> cargo clean + suppression des artefacts copiés

NAME    := hbc-rs
TARGET  := armv6k-nintendo-3ds
EXTS    := 3dsx elf smdh

.PHONY: all release debug copy run boot test clean

all: release

release:
	cargo 3ds build --release
	@$(MAKE) --no-print-directory copy PROFILE=release

debug:
	cargo 3ds build
	@$(MAKE) --no-print-directory copy PROFILE=debug

copy:
	@for ext in $(EXTS); do \
		f=target/$(TARGET)/$(PROFILE)/$(NAME).$$ext; \
		if [ -f "$$f" ]; then cp "$$f" . && echo "copié : $(NAME).$$ext"; fi; \
	done

run: release
	cargo 3ds run --release

boot: release
	cp $(NAME).3dsx boot.3dsx
	@echo "boot.3dsx prêt : copie-le à la racine de la carte SD"

test:
	cargo test --lib

clean:
	cargo clean
	rm -f $(addprefix $(NAME).,$(EXTS)) boot.3dsx
	rm -rf romfs/gfx
