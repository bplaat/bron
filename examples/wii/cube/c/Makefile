NAME := cube
include ../../../../tools/wii-toolchain/wii.mk

target/cube.tpl: assets/cube.scf assets/crate.jpg | $(TOOLCHAIN_LIB)/libogc.a
	@mkdir -p target
	cd target && $(abspath $(GXTEXCONV)) -s ../assets/cube.scf -o cube.tpl

target/main.o: target/cube.tpl
