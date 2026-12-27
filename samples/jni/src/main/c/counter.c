#include <jni.h>

JNIEXPORT jint JNICALL Java_dev_droidnest_counter_MainActivity_adjust__I(
    JNIEnv *env, jclass type, jint value) {
    return value * 3 + 1;
}

JNIEXPORT jint JNICALL Java_dev_droidnest_counter_MainActivity_adjust__II(
    JNIEnv *env, jclass type, jint value, jint delta) {
    return value + delta;
}
