# Wrapper around cargo-3ds: builds, then copies the artifacts to the root.
#   make            -> release build + copy
#   make debug      -> debug build + copy
#   make run        -> release build + send via 3dslink (netloader: Y button in hbmenu)
#   make boot       -> release build + copy as boot.3dsx (goes at the root of the SD card)
#   make test       -> portable logic tests, on PC
#   make clean      -> cargo clean + remove the copied artifacts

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
		if [ -f "$$f" ]; then cp "$$f" . && echo "copied: $(NAME).$$ext"; fi; \
	done

run: release
	cargo 3ds run --release

boot: release
	cp $(NAME).3dsx boot.3dsx
	@echo "boot.3dsx ready: copy it to the root of the SD card"

test:
	cargo test --lib

clean:
	cargo clean
	rm -f $(addprefix $(NAME).,$(EXTS)) boot.3dsx
	rm -rf romfs/gfx
