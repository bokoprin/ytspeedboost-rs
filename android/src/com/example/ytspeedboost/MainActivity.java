package com.example.ytspeedboost;

import android.annotation.SuppressLint;
import android.app.Activity;
import android.content.ComponentCallbacks2;
import android.content.Intent;
import android.content.pm.ActivityInfo;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.graphics.Insets;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.PowerManager;
import android.view.DisplayCutout;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.webkit.CookieManager;
import android.webkit.JavascriptInterface;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;
import android.window.OnBackInvokedCallback;
import android.window.OnBackInvokedDispatcher;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.util.Locale;

public final class MainActivity extends Activity implements SpeedOverlay.Listener {
    private static final String HOME_URL = "https://m.youtube.com/";
    private static final byte[] EMPTY_BYTES = new byte[0];

    private FrameLayout root;
    private WebView webView;
    private SpeedOverlay overlay;
    private View customView;
    private WebChromeClient.CustomViewCallback customViewCallback;
    private OnBackInvokedCallback backCallback;
    private boolean backCallbackRegistered = false;
    private boolean onAuthPage = false;
    private boolean controllerConnected = false;
    private boolean hasVideo = false;
    private int videoCount = 0;
    private String adReason = "";
    private String controllerError = "";
    private String lastUrl = HOME_URL;

    private int lastJsInsetLeft = -1;
    private int lastJsInsetTop = -1;
    private int lastJsInsetRight = -1;
    private int lastJsInsetBottom = -1;

    @SuppressLint("SetJavaScriptEnabled")
    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);

        configureDisplayCutout();

        File cfg = new File(getFilesDir(), "ytsb.cfg");
        NativeCore.nativeInit(cfg.getAbsolutePath());
        setRequestedOrientation(NativeCore.nativeOnCreate());

        root = new FrameLayout(this);
        root.setBackgroundColor(Color.BLACK);

        overlay = new SpeedOverlay(this, this);
        createAndAttachWebView();
        root.addView(overlay, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT));
        overlay.bringToFront();

        setContentView(root);
        applyWindowInsetsListener();
        refreshOverlayState();
        updateBackCallbackState();

        String sharedUrl = resolveLaunchUrl(getIntent());
        if (sharedUrl != null) {
            lastUrl = sharedUrl;
            webView.loadUrl(sharedUrl);
        } else if (savedInstanceState != null && webView.restoreState(savedInstanceState) != null) {
            String restored = webView.getUrl();
            if (restored != null && !restored.isEmpty()) {
                lastUrl = restored;
                onAuthPage = (NativeCore.nativeClassifyUrl(restored) == NativeCore.NAV_AUTH_WEBVIEW);
                refreshOverlayState();
            }
        } else {
            lastUrl = HOME_URL;
            webView.loadUrl(HOME_URL);
        }
    }

    private void configureDisplayCutout() {
        if (Build.VERSION.SDK_INT >= 28 && Build.VERSION.SDK_INT < 35) {
            WindowManager.LayoutParams lp = getWindow().getAttributes();
            lp.layoutInDisplayCutoutMode =
                    WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
            getWindow().setAttributes(lp);
        }
    }

    private void createAndAttachWebView() {
        webView = new WebView(this);
        webView.setBackgroundColor(Color.BLACK);
        configureWebView(webView);
        FrameLayout.LayoutParams wvLp = new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT);
        root.addView(webView, 0, wvLp);
    }

    private void destroyWebViewSafely() {
        if (webView == null) {
            return;
        }
        try {
            webView.stopLoading();
            webView.setWebViewClient(null);
            webView.setWebChromeClient(null);
            webView.removeJavascriptInterface("YTBoostNative");
            if (root != null) {
                root.removeView(webView);
            }
            webView.destroy();
        } catch (Throwable ignored) {}
        webView = null;
    }

    @Override
    protected void onSaveInstanceState(Bundle outState) {
        super.onSaveInstanceState(outState);
        if (webView != null) {
            webView.saveState(outState);
        }
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        exitAllFullscreen(true);
        setRequestedOrientation(NativeCore.nativeOnNewIntent());
        String url = resolveLaunchUrl(intent);
        if (url != null && webView != null) {
            lastUrl = url;
            resetControllerState();
            webView.loadUrl(url);
        }
        refreshOverlayState();
        updateBackCallbackState();
    }

    private void resetControllerState() {
        controllerConnected = false;
        hasVideo = false;
        videoCount = 0;
        adReason = "";
        controllerError = "";
    }

    @Override
    protected void onStart() {
        super.onStart();
        if (webView != null) {
            webView.onResume();
            webView.resumeTimers();
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (NativeCore.nativeIsFullscreen()) {
            enterImmersiveMode();
            setRequestedOrientation(NativeCore.nativeOnResume());
        } else {
            exitImmersiveMode();
            setRequestedOrientation(NativeCore.nativeOnResume());
        }
        refreshOverlayState();
        updateBackCallbackState();
    }

    @Override
    protected void onPause() {
        if (overlay != null) {
            overlay.hidePanel();
        }
        CookieManager.getInstance().flush();
        super.onPause();
    }

    @Override
    protected void onStop() {
        PowerManager pm = (PowerManager) getSystemService(POWER_SERVICE);
        boolean screenInteractive = pm == null || pm.isInteractive();
        if (screenInteractive && NativeCore.nativeOnStop(isChangingConfigurations())) {
            cleanupFullscreenViewsAndOrientation(true);
        }
        NativeCore.nativeFlushConfig();
        CookieManager.getInstance().flush();
        if (webView != null) {
            webView.onPause();
            webView.pauseTimers();
        }
        updateBackCallbackState();
        super.onStop();
    }

    @Override
    public void onTrimMemory(int level) {
        super.onTrimMemory(level);
        // Never clear WebView cache on TRIM_MEMORY_UI_HIDDEN (20), which fires on every Home press.
        if (webView != null
                && (level == ComponentCallbacks2.TRIM_MEMORY_RUNNING_CRITICAL
                    || level >= ComponentCallbacks2.TRIM_MEMORY_BACKGROUND)) {
            webView.clearCache(false);
        }
    }

    @Override
    protected void onDestroy() {
        if (overlay != null) {
            overlay.hidePanel();
        }
        unregisterModernBackCallback();
        NativeCore.nativeFlushConfig();
        NativeCore.nativeExitFullscreen();
        cleanupFullscreenViewsAndOrientation(false);
        destroyWebViewSafely();
        super.onDestroy();
    }

    @SuppressLint({"SetJavaScriptEnabled", "AddJavascriptInterface"})
    private void configureWebView(WebView wv) {
        WebSettings s = wv.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setMediaPlaybackRequiresUserGesture(false);
        s.setUseWideViewPort(true);
        s.setLoadWithOverviewMode(true);
        s.setAllowFileAccess(false);
        s.setAllowContentAccess(false);
        s.setSupportMultipleWindows(false);
        s.setCacheMode(WebSettings.LOAD_DEFAULT);

        CookieManager.getInstance().setAcceptThirdPartyCookies(wv, true);

        wv.addJavascriptInterface(new JsBridge(), "YTBoostNative");
        wv.setWebViewClient(new YtWebViewClient());
        wv.setWebChromeClient(new YtWebChromeClient());
    }

    private void applyWindowInsetsListener() {
        root.setOnApplyWindowInsetsListener((v, insets) -> {
            int left = 0;
            int top = 0;
            int right = 0;
            int bottom = 0;
            int imeBottom = 0;
            if (Build.VERSION.SDK_INT >= 30) {
                Insets bars = insets.getInsets(
                        WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
                Insets ime = insets.getInsets(WindowInsets.Type.ime());
                left = bars.left;
                top = bars.top;
                right = bars.right;
                bottom = bars.bottom;
                imeBottom = Math.max(bottom, ime.bottom);
            } else {
                left = insets.getSystemWindowInsetLeft();
                top = insets.getSystemWindowInsetTop();
                right = insets.getSystemWindowInsetRight();
                bottom = insets.getSystemWindowInsetBottom();
                if (Build.VERSION.SDK_INT >= 28) {
                    DisplayCutout cutout = insets.getDisplayCutout();
                    if (cutout != null) {
                        left = Math.max(left, cutout.getSafeInsetLeft());
                        top = Math.max(top, cutout.getSafeInsetTop());
                        right = Math.max(right, cutout.getSafeInsetRight());
                        bottom = Math.max(bottom, cutout.getSafeInsetBottom());
                    }
                }
                imeBottom = bottom;
            }

            if (webView != null) {
                FrameLayout.LayoutParams lp = (FrameLayout.LayoutParams) webView.getLayoutParams();
                int targetLeft = NativeCore.nativeIsFullscreen() ? 0 : left;
                int targetTop = NativeCore.nativeIsFullscreen() ? 0 : top;
                int targetRight = NativeCore.nativeIsFullscreen() ? 0 : right;
                int targetBottom = NativeCore.nativeIsFullscreen() ? 0 : imeBottom;
                if (lp.leftMargin != targetLeft || lp.topMargin != targetTop
                        || lp.rightMargin != targetRight || lp.bottomMargin != targetBottom) {
                    lp.setMargins(targetLeft, targetTop, targetRight, targetBottom);
                    webView.setLayoutParams(lp);
                }
            }

            if (overlay != null) {
                overlay.setSafeInsets(left, top);
            }

            if (NativeCore.nativeIsFauxFullscreen()) {
                pushSafeInsetsToJs(left, top, right, bottom);
            } else {
                lastJsInsetLeft = -1;
            }

            if (Build.VERSION.SDK_INT >= 30) {
                return WindowInsets.CONSUMED;
            }
            return insets.consumeSystemWindowInsets();
        });
    }

    private void pushSafeInsetsToJs(int left, int top, int right, int bottom) {
        if (webView == null) return;
        if (left == lastJsInsetLeft && top == lastJsInsetTop
                && right == lastJsInsetRight && bottom == lastJsInsetBottom) {
            return;
        }
        lastJsInsetLeft = left;
        lastJsInsetTop = top;
        lastJsInsetRight = right;
        lastJsInsetBottom = bottom;
        String js = "window.YTBoostFullscreenSettings&&window.YTBoostFullscreenSettings.setSafeInsets("
                + left + "," + top + "," + right + "," + bottom + ");";
        webView.evaluateJavascript(js, null);
    }

    private boolean shouldInterceptBack() {
        return (overlay != null && overlay.isPanelOpen())
                || NativeCore.nativeIsFullscreen()
                || (webView != null && webView.canGoBack());
    }

    private void updateBackCallbackState() {
        if (Build.VERSION.SDK_INT < 33) {
            return;
        }
        boolean wantRegistered = shouldInterceptBack();
        if (wantRegistered && !backCallbackRegistered) {
            if (backCallback == null) {
                backCallback = this::handleBackAction;
            }
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    OnBackInvokedDispatcher.PRIORITY_DEFAULT, backCallback);
            backCallbackRegistered = true;
        } else if (!wantRegistered && backCallbackRegistered) {
            unregisterModernBackCallback();
        }
    }

    private void unregisterModernBackCallback() {
        if (Build.VERSION.SDK_INT >= 33 && backCallbackRegistered && backCallback != null) {
            try {
                getOnBackInvokedDispatcher().unregisterOnBackInvokedCallback(backCallback);
            } catch (Throwable ignored) {}
            backCallbackRegistered = false;
        }
    }

    @SuppressWarnings("deprecation")
    @Override
    public void onBackPressed() {
        handleBackAction();
    }

    private void handleBackAction() {
        if (overlay != null && overlay.isPanelOpen()) {
            overlay.hidePanel();
            updateBackCallbackState();
            return;
        }
        if (NativeCore.nativeIsFullscreen()) {
            exitAllFullscreen(true);
            updateBackCallbackState();
            return;
        }
        if (webView != null && webView.canGoBack()) {
            webView.goBack();
            updateBackCallbackState();
            return;
        }
        finish();
    }

    @Override
    public void onCommand(int cmd) {
        float userRate = NativeCore.nativeDispatchSpeed(cmd);
        boolean adBoost = NativeCore.nativeIsAdBoostEnabled();
        syncSpeedToJs(userRate, adBoost);
        refreshOverlayState();
    }

    @Override
    public void onPresetRate(float rate) {
        float userRate = NativeCore.nativeSetRate(rate);
        boolean adBoost = NativeCore.nativeIsAdBoostEnabled();
        syncSpeedToJs(userRate, adBoost);
        refreshOverlayState();
    }

    @Override
    public void onPanelVisibilityChanged(boolean open) {
        updateBackCallbackState();
    }

    private void syncSpeedToJs(float userRate, boolean adBoostEnabled) {
        if (webView == null || onAuthPage) return;
        String js = "window.YTBoost&&(window.YTBoost.setUserRate("
                + userRate + "),window.YTBoost.setAdBoostEnabled("
                + (adBoostEnabled ? "true" : "false") + "));";
        webView.evaluateJavascript(js, null);
    }

    private void injectController(String url) {
        if (webView == null || onAuthPage) return;
        if (NativeCore.nativeClassifyUrl(url != null ? url : "") != NativeCore.NAV_ALLOW_WEBVIEW) {
            return;
        }
        String script = NativeCore.nativeGetControllerScript();
        if (script == null || script.isEmpty()) {
            return;
        }
        float userRate = NativeCore.nativeGetUserRate();
        boolean adBoost = NativeCore.nativeIsAdBoostEnabled();
        String seed = "window.__ytsbInit={rate:" + userRate + ",adBoost:" + (adBoost ? "true" : "false") + "};";
        webView.evaluateJavascript(seed + script, null);
    }

    private void refreshOverlayState() {
        if (overlay == null) return;
        overlay.setVisibility(onAuthPage ? View.GONE : View.VISIBLE);
        overlay.updateState(
                NativeCore.nativeGetUserRate(),
                NativeCore.nativeIsAdDetected(),
                NativeCore.nativeIsAdBoostEnabled(),
                controllerConnected,
                hasVideo,
                videoCount,
                adReason,
                controllerError);
    }

    private boolean isTrustedTopLevelPage() {
        if (isFinishing() || isDestroyed() || onAuthPage || webView == null) {
            return false;
        }
        String currentUrl = webView.getUrl();
        return currentUrl != null
                && NativeCore.nativeClassifyUrl(currentUrl) == NativeCore.NAV_ALLOW_WEBVIEW;
    }

    private void enterImmersiveMode() {
        Window window = getWindow();
        window.addFlags(WindowManager.LayoutParams.FLAG_FULLSCREEN
                | WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        if (Build.VERSION.SDK_INT >= 30) {
            WindowInsetsController ctrl = window.getInsetsController();
            if (ctrl != null) {
                ctrl.hide(WindowInsets.Type.statusBars() | WindowInsets.Type.navigationBars());
                ctrl.setSystemBarsBehavior(
                        WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
            }
        } else {
            window.getDecorView().setSystemUiVisibility(
                    View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                            | View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                            | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                            | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                            | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                            | View.SYSTEM_UI_FLAG_FULLSCREEN);
        }
    }

    @SuppressWarnings("deprecation")
    private void exitImmersiveMode() {
        Window window = getWindow();
        window.clearFlags(WindowManager.LayoutParams.FLAG_FULLSCREEN
                | WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        if (Build.VERSION.SDK_INT >= 30) {
            WindowInsetsController ctrl = window.getInsetsController();
            if (ctrl != null) {
                ctrl.show(WindowInsets.Type.statusBars() | WindowInsets.Type.navigationBars());
            }
        } else {
            window.getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_VISIBLE);
        }
    }

    private void enterFauxFullscreenUi() {
        if (!isTrustedTopLevelPage()) {
            return;
        }
        int orientation = NativeCore.nativeEnterFullscreen(true);
        enterImmersiveMode();
        setRequestedOrientation(orientation);
        if (overlay != null) {
            overlay.bringToFront();
        }
        if (root != null) {
            root.requestApplyInsets();
        }
        updateBackCallbackState();
    }

    private void exitAllFullscreen(boolean notifyJs) {
        NativeCore.nativeExitFullscreen();
        cleanupFullscreenViewsAndOrientation(notifyJs);
        updateBackCallbackState();
    }

    private void cleanupFullscreenViewsAndOrientation(boolean notifyJs) {
        lastJsInsetLeft = -1;
        if (customView != null) {
            if (root != null) {
                root.removeView(customView);
            }
            customView = null;
            if (webView != null) {
                webView.setVisibility(View.VISIBLE);
            }
        }
        if (customViewCallback != null) {
            try {
                customViewCallback.onCustomViewHidden();
            } catch (Throwable ignored) {}
            customViewCallback = null;
        }
        if (notifyJs && webView != null) {
            webView.evaluateJavascript(
                    "window.YTBoostFullscreenSettings&&window.YTBoostFullscreenSettings.exitFauxFromNative();",
                    null);
        }
        exitImmersiveMode();
        setRequestedOrientation(ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED);
        if (overlay != null) {
            overlay.bringToFront();
        }
        if (root != null) {
            root.requestApplyInsets();
        }
    }

    private static String normalizeYoutubeHttp(String url) {
        if (url == null) return null;
        String lower = url.toLowerCase(Locale.US);
        if (lower.startsWith("http://")) {
            String upgraded = "https://" + url.substring(7);
            if (NativeCore.nativeClassifyUrl(upgraded) == NativeCore.NAV_ALLOW_WEBVIEW) {
                return upgraded;
            }
        }
        return url;
    }

    private String resolveLaunchUrl(Intent intent) {
        String raw = extractSharedUrl(intent);
        if (raw == null) return null;
        String normalized = normalizeYoutubeHttp(raw);
        if (NativeCore.nativeClassifyUrl(normalized) == NativeCore.NAV_ALLOW_WEBVIEW) {
            return normalized;
        }
        return null;
    }

    private static String extractSharedUrl(Intent intent) {
        if (intent == null) return null;
        String action = intent.getAction();
        if (Intent.ACTION_VIEW.equals(action) && intent.getDataString() != null) {
            return intent.getDataString().trim();
        }
        if (Intent.ACTION_SEND.equals(action)) {
            String text = intent.getStringExtra(Intent.EXTRA_TEXT);
            if (text != null) {
                String trimmed = text.trim();
                String lower = trimmed.toLowerCase(Locale.US);
                int idx = lower.indexOf("https://");
                if (idx < 0) idx = lower.indexOf("http://");
                if (idx >= 0) {
                    int end = trimmed.length();
                    for (int i = idx; i < trimmed.length(); i++) {
                        char c = trimmed.charAt(i);
                        if (Character.isWhitespace(c)) {
                            end = i;
                            break;
                        }
                    }
                    return trimmed.substring(idx, end);
                }
            }
        }
        return null;
    }

    private void openExternal(String url) {
        try {
            Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(url));
            intent.addCategory(Intent.CATEGORY_BROWSABLE);
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            startActivity(intent);
        } catch (Throwable ignored) {}
    }

    private final class JsBridge {
        @JavascriptInterface
        public void onState(
                boolean isAd,
                boolean hasVideo,
                int videoCount,
                String adReason,
                String lastError) {
            runOnUiThread(() -> {
                if (!isTrustedTopLevelPage()) return;
                controllerConnected = true;
                MainActivity.this.hasVideo = hasVideo;
                MainActivity.this.videoCount = Math.max(0, videoCount);
                MainActivity.this.adReason = adReason != null ? adReason : "";
                MainActivity.this.controllerError = lastError != null ? lastError : "";
                NativeCore.nativeUpdateWebState(isAd);
                refreshOverlayState();
            });
        }

        @JavascriptInterface
        public void enterFauxFullscreen() {
            runOnUiThread(MainActivity.this::enterFauxFullscreenUi);
        }

        @JavascriptInterface
        public void exitFauxFullscreen() {
            runOnUiThread(() -> {
                if (!isTrustedTopLevelPage()) return;
                exitAllFullscreen(false);
            });
        }
    }

    private final class YtWebViewClient extends WebViewClient {
        @Override
        public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
            String url = request != null && request.getUrl() != null ? request.getUrl().toString() : "";
            int decision = NativeCore.nativeClassifyUrl(url);
            if (decision == NativeCore.NAV_ALLOW_WEBVIEW || decision == NativeCore.NAV_AUTH_WEBVIEW) {
                return false;
            }
            if (decision == NativeCore.NAV_OPEN_EXTERNAL
                    && request != null
                    && (request.isForMainFrame() || request.hasGesture())) {
                openExternal(url);
                return true;
            }
            return true;
        }

        @Override
        public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
            if (request == null || request.isForMainFrame()) {
                return null;
            }
            String url = request.getUrl() != null ? request.getUrl().toString() : "";
            if (NativeCore.nativeShouldBlockSubresource(url)) {
                return new WebResourceResponse(
                        "text/plain",
                        "utf-8",
                        200,
                        "OK",
                        null,
                        new ByteArrayInputStream(EMPTY_BYTES));
            }
            return null;
        }

        @Override
        public void onPageStarted(WebView view, String url, Bitmap favicon) {
            super.onPageStarted(view, url, favicon);
            String safeUrl = url != null ? url : "";
            lastUrl = safeUrl.isEmpty() ? HOME_URL : safeUrl;
            int decision = NativeCore.nativeClassifyUrl(safeUrl);
            onAuthPage = (decision == NativeCore.NAV_AUTH_WEBVIEW);
            resetControllerState();
            if (NativeCore.nativeOnPageStarted(safeUrl)) {
                cleanupFullscreenViewsAndOrientation(false);
            }
            refreshOverlayState();
            updateBackCallbackState();
        }

        @Override
        public void doUpdateVisitedHistory(WebView view, String url, boolean isReload) {
            super.doUpdateVisitedHistory(view, url, isReload);
            String safeUrl = url != null ? url : "";
            if (!safeUrl.isEmpty()) {
                lastUrl = safeUrl;
            }
            int decision = NativeCore.nativeClassifyUrl(safeUrl);
            boolean newAuth = (decision == NativeCore.NAV_AUTH_WEBVIEW);
            boolean authChanged = (newAuth != onAuthPage);
            onAuthPage = newAuth;
            if (NativeCore.nativeOnSpaNavigation(safeUrl)) {
                cleanupFullscreenViewsAndOrientation(true);
            }
            if (authChanged && !onAuthPage) {
                injectController(safeUrl);
            }
            refreshOverlayState();
            updateBackCallbackState();
        }

        @Override
        public void onPageFinished(WebView view, String url) {
            super.onPageFinished(view, url);
            String safeUrl = url != null ? url : "";
            int decision = NativeCore.nativeClassifyUrl(safeUrl);
            onAuthPage = (decision == NativeCore.NAV_AUTH_WEBVIEW);
            if (decision == NativeCore.NAV_ALLOW_WEBVIEW) {
                injectController(safeUrl);
            }
            refreshOverlayState();
            updateBackCallbackState();
        }

        @Override
        public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
            if (view != webView || isFinishing() || isDestroyed()) {
                return true;
            }
            String recoverUrl = (lastUrl != null && NativeCore.nativeClassifyUrl(lastUrl) == NativeCore.NAV_ALLOW_WEBVIEW)
                    ? lastUrl : HOME_URL;
            onAuthPage = false;
            NativeCore.nativeExitFullscreen();
            resetControllerState();
            cleanupFullscreenViewsAndOrientation(false);
            destroyWebViewSafely();
            createAndAttachWebView();
            if (overlay != null) {
                overlay.bringToFront();
            }
            if (root != null) {
                root.requestApplyInsets();
            }
            refreshOverlayState();
            webView.loadUrl(recoverUrl);
            updateBackCallbackState();
            return true;
        }
    }

    private final class YtWebChromeClient extends WebChromeClient {
        @Override
        public void onShowCustomView(View view, CustomViewCallback callback) {
            if (isFinishing() || isDestroyed()) {
                if (callback != null) callback.onCustomViewHidden();
                return;
            }
            if (customView != null) {
                if (callback != null) callback.onCustomViewHidden();
                return;
            }
            if (overlay != null) {
                overlay.hidePanel();
            }
            if (NativeCore.nativeIsFauxFullscreen() && webView != null) {
                webView.evaluateJavascript(
                        "window.YTBoostFullscreenSettings&&window.YTBoostFullscreenSettings.exitFauxFromNative();",
                        null);
            }
            customView = view;
            customViewCallback = callback;
            if (webView != null) {
                webView.setVisibility(View.GONE);
            }
            root.addView(view, 0, new FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT));
            if (overlay != null) {
                overlay.bringToFront();
            }
            int orientation = NativeCore.nativeEnterFullscreen(false);
            enterImmersiveMode();
            setRequestedOrientation(orientation);
            root.requestApplyInsets();
            updateBackCallbackState();
        }

        @Override
        public void onHideCustomView() {
            exitAllFullscreen(true);
        }
    }
}
