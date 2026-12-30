package com.example.ytspeedboost;

public final class NativeCore {
    static {
        System.loadLibrary("ytspeedboost");
    }

    public static final int NAV_ALLOW_WEBVIEW = 0;
    public static final int NAV_AUTH_WEBVIEW = 1;
    public static final int NAV_OPEN_EXTERNAL = 2;
    public static final int NAV_BLOCK = 3;

    public static final int CMD_INCREASE_SMALL = 0;
    public static final int CMD_DECREASE_SMALL = 1;
    public static final int CMD_INCREASE_LARGE = 2;
    public static final int CMD_DECREASE_LARGE = 3;
    public static final int CMD_INCREASE_BY_TWO = 4;
    public static final int CMD_DECREASE_BY_TWO = 5;
    public static final int CMD_TOGGLE_AD_BOOST = 6;

    private NativeCore() {}

    public static native void nativeInit(String configPath);
    public static native float nativeDispatchSpeed(int cmd);
    public static native float nativeSetRate(float rate);
    public static native void nativeFlushConfig();
    public static native float nativeGetUserRate();
    public static native float nativeGetEffectiveRate();
    public static native boolean nativeIsAdBoostEnabled();
    public static native boolean nativeIsAdDetected();
    public static native float nativeUpdateWebState(boolean isAd);
    public static native int nativeClassifyUrl(String url);
    public static native boolean nativeShouldBlockSubresource(String url);
    public static native String nativeGetControllerScript();
    public static native int nativeOnCreate();
    public static native int nativeOnNewIntent();
    public static native int nativeOnResume();
    public static native boolean nativeOnStop(boolean isChangingConfigs);
    public static native boolean nativeOnPageStarted(String url);
    public static native boolean nativeOnSpaNavigation(String url);
    public static native int nativeEnterFullscreen(boolean isFaux);
    public static native int nativeExitFullscreen();
    public static native boolean nativeIsFullscreen();
    public static native boolean nativeIsFauxFullscreen();
}
