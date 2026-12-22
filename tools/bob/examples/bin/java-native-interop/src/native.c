#include <com_example_hello_Native.h>

JNIEXPORT jint JNICALL Java_com_example_hello_Native_multiply(JNIEnv*, jclass, jint a, jint b) {
    return a * b;
}
