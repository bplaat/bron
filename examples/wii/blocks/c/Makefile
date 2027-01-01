NAME := blocks
include ../../../../tools/wii-toolchain/wii.mk

# Convert the block images to a TPL texture file with gxtexconv
target/materials.tpl: assets/materials.scf $(wildcard assets/*.png) | $(TOOLCHAIN_LIB)/libogc.a
	@mkdir -p target
	cd target && $(abspath $(GXTEXCONV)) -s ../assets/materials.scf -o materials.tpl

target/main.o: target/materials.tpl
