.PHONY: dev appimage

APPIMAGE_DIR ?= target/AppDir
LINUXDEPLOY ?= linuxdeploy

dev:
	cargo run --no-default-features

appimage:
	cargo build --release
	$(LINUXDEPLOY) --appdir $(APPIMAGE_DIR) --executable target/release/apiary --desktop-file installer/apiary.desktop --output appimage