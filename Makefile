.PHONY: build dev appimage

APPIMAGE_DIR ?= target/AppDir
LINUXDEPLOY ?= linuxdeploy
STRIP ?= strip

build:
	cargo build --release

dev:
	cargo run --no-default-features

appimage: build
	$(STRIP) --strip-all target/release/apiary
	$(LINUXDEPLOY) --appdir $(APPIMAGE_DIR) --executable target/release/apiary --desktop-file installer/apiary.desktop --output appimage