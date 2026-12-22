#include <android/api-level.h>
#include <com_example_device_Device.h>

JNIEXPORT jint JNICALL Java_com_example_device_Device_apiLevel(JNIEnv*, jclass) {
    return android_get_device_api_level();
}
