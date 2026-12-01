# Installs LEGO Rock Raiders into root/ where its setup does, from the installed game in game/,
# winxp-image/disk.mjs copies root/ onto the C: drive
APP := Program Files/LEGO Media/Games/Rock Raiders

root: game/LegoRR.exe Makefile
	rm -rf $@
	mkdir -p "$@/Program Files/LEGO Media/Games"
	cp -R game "$@/$(APP)"
	find $@ -name .DS_Store -delete
