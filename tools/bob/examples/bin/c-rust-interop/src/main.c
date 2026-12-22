#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

int32_t rust_add(int32_t a, int32_t b);
char* rust_greet(const char* name);
void rust_free(char* text);

int main(void) {
    char* text = rust_greet("Bastiaan");
    printf("%s\n", text);
    rust_free(text);

    printf("Hello add %d!\n", rust_add(3, 4));
    return EXIT_SUCCESS;
}
