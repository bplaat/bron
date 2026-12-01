.DELETE_ON_ERROR:

triangle.exe: main.c resource.o Makefile
	tcc -std=c99 -Wall -DUNICODE -D_UNICODE main.c resource.o -ld3d9 -lcomctl32 -o $@

resource.o: resource.rc app.manifest Makefile
	windres $< $@
