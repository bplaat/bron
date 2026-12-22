#include <com_example_calculator_Calculator.h>

JNIEXPORT jint JNICALL Java_com_example_calculator_Calculator_subtract(JNIEnv*, jclass, jint a, jint b) {
    return a - b;
}
