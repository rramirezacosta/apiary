.PHONY: build windows dev appimage

APPIMAGE_DIR ?= target/AppDir
LINUXDEPLOY ?= linuxdeploy
STRIP ?= strip

build:
	cargo build --release

windows:
	cargo rustc --release --no-default-features --target x86_64-pc-windows-gnu -- -C strip=symbols

dev:
	cargo run --no-default-features

appimage: build
	$(STRIP) --strip-all target/release/apiary
	install -Dm644 build/icons/app_256.png $(APPIMAGE_DIR)/usr/share/icons/hicolor/256x256/apps/apiary.png
	$(LINUXDEPLOY) --appdir $(APPIMAGE_DIR) --executable target/release/apiary --desktop-file installer/apiary.desktop --output appimage