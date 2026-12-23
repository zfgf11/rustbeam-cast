# Keep JNI callbacks and native bridge methods intact under R8
-keep class me.rustbeam.cast.receiver.NativeBridge {
    native <methods>;
}
-keep class me.rustbeam.cast.receiver.NativeBridge$ReceiverCallback {
    <methods>;
}
-keepclassmembers class * implements me.rustbeam.cast.receiver.NativeBridge$ReceiverCallback {
    public void onEncodedFrame(byte[], long, boolean);
    public void onAudioFrame(byte[], long);
    public void onStats(double, double, int);
}
-keep class me.rustbeam.cast.receiver.NativeBridge$SlotCallback {
    <methods>;
}
-keepclassmembers class * implements me.rustbeam.cast.receiver.NativeBridge$SlotCallback {
    public void onSlotFrame(int, byte[], long, boolean);
    public void onSlotEvent(int, boolean, java.lang.String);
}
