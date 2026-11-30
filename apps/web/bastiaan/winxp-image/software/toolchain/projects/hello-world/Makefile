.DELETE_ON_ERROR:

hello-world.exe: main.c resource.o Makefile
	tcc -std=c99 -Wall -DUNICODE -D_UNICODE main.c resource.o -lgdi32 -lcomctl32 -o $@

resource.o: resource.rc app.manifest Makefile
	windres $< $@
