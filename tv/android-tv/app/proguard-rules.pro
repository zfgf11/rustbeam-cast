# Keep JNI callbacks and native bridge methods intact under R8
-keep class com.vectorbeam.receiver.NativeBridge {
    native <methods>;
}
-keep class com.vectorbeam.receiver.NativeBridge$ReceiverCallback {
    <methods>;
}
-keepclassmembers class * implements com.vectorbeam.receiver.NativeBridge$ReceiverCallback {
    public void onEncodedFrame(byte[], long, boolean);
    public void onAudioFrame(byte[], long);
    public void onStats(double, double, int);
}
-keep class com.vectorbeam.receiver.NativeBridge$SlotCallback {
    <methods>;
}
-keepclassmembers class * implements com.vectorbeam.receiver.NativeBridge$SlotCallback {
    public void onSlotFrame(int, byte[], long, boolean);
    public void onSlotEvent(int, boolean, java.lang.String);
}
