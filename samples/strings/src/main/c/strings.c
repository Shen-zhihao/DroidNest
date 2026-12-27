#include <jni.h>

JNIEXPORT jstring JNICALL Java_dev_droidnest_strings_MainActivity_local(
    JNIEnv *env, jclass type, jstring value) {
    return (jstring)(*env)->NewLocalRef(env, value);
}

JNIEXPORT jint JNICALL Java_dev_droidnest_strings_MainActivity_units(
    JNIEnv *env, jclass type, jstring value) {
    return (*env)->GetStringLength(env, value);
}

JNIEXPORT jint JNICALL Java_dev_droidnest_strings_MainActivity_bytes(
    JNIEnv *env, jclass type, jstring value) {
    return (*env)->GetStringUTFLength(env, value);
}

JNIEXPORT jstring JNICALL Java_dev_droidnest_strings_MainActivity_copy(
    JNIEnv *env, jclass type, jstring value) {
    jstring alias = (jstring)(*env)->NewLocalRef(env, value);
    const char *chars = (*env)->GetStringUTFChars(env, alias, NULL);
    jstring result = (*env)->NewStringUTF(env, chars);
    (*env)->ReleaseStringUTFChars(env, alias, chars);
    (*env)->DeleteLocalRef(env, alias);
    return result;
}

JNIEXPORT jstring JNICALL Java_dev_droidnest_strings_MainActivity_prefix(
    JNIEnv *env, jclass type, jstring value, jint count) {
    const jchar *chars = (*env)->GetStringChars(env, value, NULL);
    jstring result = (*env)->NewString(env, chars, count);
    (*env)->ReleaseStringChars(env, value, chars);
    return result;
}

JNIEXPORT jstring JNICALL Java_dev_droidnest_strings_MainActivity_title(
    JNIEnv *env, jclass type) {
    return (*env)->NewStringUTF(env, "JNI \xC2\xB7 Strings");
}
