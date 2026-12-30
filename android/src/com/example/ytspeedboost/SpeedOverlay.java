package com.example.ytspeedboost;

import android.annotation.SuppressLint;
import android.content.Context;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.GradientDrawable;
import android.os.Handler;
import android.os.Looper;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;

import java.util.Locale;

/**
 * Pixel-faithful replica of v0.5.6 SpeedControlOverlay rendered inside the root FrameLayout
 * (zero PopupWindow IPC overhead for low-end devices).
 */
public final class SpeedOverlay extends FrameLayout {
    public interface Listener {
        void onCommand(int cmd);
        void onPresetRate(float rate);
        void onPanelVisibilityChanged(boolean open);
    }

    private static final int HOTSPOT_SIZE_DP = 88;
    private static final int PANEL_WIDTH_DP = 304;
    private static final int PANEL_X_DP = 8;
    private static final int PANEL_Y_DP = 92;
    private static final long AUTO_HIDE_MS = 3000L;

    private final Listener listener;
    private final Handler handler = new Handler(Looper.getMainLooper());
    private final View scrim;
    private final FrameLayout hotspot;
    private final LinearLayout panel;
    private final TextView speedText;
    private final TextView statusText;
    private Button adBoostButton;

    // Cached button drawables matching exact v0.5.6 ARGB values.
    private final GradientDrawable plusBg;
    private final GradientDrawable minusBg;
    private final GradientDrawable neutralBg;

    private boolean panelOpen = false;
    private int insetLeft = 0;
    private int insetTop = 0;
    private int lastPanelWidth = -1;

    private boolean hasRendered = false;
    private float lastUserRate = Float.NaN;
    private boolean lastAdDetected = false;
    private boolean lastAdBoostEnabled = true;
    private boolean lastConnected = false;
    private boolean lastHasVideo = false;
    private int lastVideoCount = -1;
    private String lastAdReason = "";
    private String lastError = "";

    private final Runnable hideRunnable = this::hidePanel;

    @SuppressLint({"RtlHardcoded", "ClickableViewAccessibility"})
    public SpeedOverlay(Context context, Listener listener) {
        super(context);
        this.listener = listener;
        setClickable(false);
        setFocusable(false);
        setElevation(dp(28));

        plusBg = makeButtonBg(Color.argb(184, 93, 29, 36), Color.argb(230, 209, 69, 82));
        minusBg = makeButtonBg(Color.argb(184, 29, 43, 99), Color.argb(230, 85, 115, 217));
        neutralBg = makeButtonBg(Color.argb(184, 34, 34, 40), Color.argb(176, 128, 128, 136));

        // Transparent outside-touch scrim shown only when panel is open.
        scrim = new View(context);
        scrim.setBackgroundColor(Color.TRANSPARENT);
        scrim.setVisibility(GONE);
        scrim.setOnTouchListener((v, ev) -> {
            if (ev.getActionMasked() == MotionEvent.ACTION_DOWN) {
                hidePanel();
                return true;
            }
            return false;
        });
        addView(scrim, new LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT));

        // Top-left invisible 88x88dp hotspot with subtle 14x14dp corner marker (exact v0.5.6 geometry).
        hotspot = new FrameLayout(context);
        hotspot.setContentDescription(context.getString(R.string.speed_open_desc));
        hotspot.setClickable(true);
        hotspot.setFocusable(false);
        hotspot.setBackground(new ColorDrawable(Color.argb(1, 0, 0, 0)));
        hotspot.setOnTouchListener((v, ev) -> {
            switch (ev.getActionMasked()) {
                case MotionEvent.ACTION_DOWN:
                    v.setPressed(true);
                    return true;
                case MotionEvent.ACTION_UP:
                    v.setPressed(false);
                    togglePanel();
                    return true;
                case MotionEvent.ACTION_CANCEL:
                    v.setPressed(false);
                    return true;
                default:
                    return true;
            }
        });

        View marker = new View(context);
        GradientDrawable markerBg = new GradientDrawable();
        markerBg.setShape(GradientDrawable.RECTANGLE);
        markerBg.setCornerRadius(dp(3));
        markerBg.setColor(Color.argb(90, 32, 32, 32));
        markerBg.setStroke(dp(1), Color.argb(110, 255, 255, 255));
        marker.setBackground(markerBg);
        LayoutParams markerLp = new LayoutParams(dp(14), dp(14), Gravity.TOP | Gravity.LEFT);
        markerLp.leftMargin = dp(4);
        markerLp.topMargin = dp(4);
        hotspot.addView(marker, markerLp);

        addView(hotspot, hotspotLayoutParams());

        // Floating control panel (exact v0.5.6 layout, colors, borders, typography, texts).
        panel = new LinearLayout(context);
        panel.setOrientation(LinearLayout.VERTICAL);
        panel.setPadding(dp(16), dp(10), dp(16), dp(16));
        GradientDrawable panelBg = new GradientDrawable();
        panelBg.setCornerRadius(dp(16));
        panelBg.setColor(Color.argb(210, 8, 8, 8));
        panelBg.setStroke(dp(2), Color.argb(230, 255, 255, 255));
        panel.setBackground(panelBg);
        panel.setClickable(true);
        panel.setElevation(dp(30));
        panel.setVisibility(GONE);
        panel.setOnTouchListener((v, ev) -> {
            if (ev.getActionMasked() == MotionEvent.ACTION_DOWN) {
                restartAutoHide();
            }
            return false;
        });

        speedText = new TextView(context);
        speedText.setTextColor(Color.WHITE);
        speedText.setTextSize(TypedValue.COMPLEX_UNIT_SP, 18f);
        speedText.setTypeface(Typeface.DEFAULT_BOLD);
        speedText.setGravity(Gravity.CENTER);
        panel.addView(speedText, new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT));

        // Row 1: +.25, +1, +2X, 1x
        LinearLayout row1 = makeRow(context);
        row1.addView(makeCmdButton(context, "+.25", NativeCore.CMD_INCREASE_SMALL));
        row1.addView(makeCmdButton(context, "+1", NativeCore.CMD_INCREASE_LARGE));
        row1.addView(makeCmdButton(context, "+2X", NativeCore.CMD_INCREASE_BY_TWO));
        row1.addView(makePresetButton(context, "1x", 1.0f));
        panel.addView(row1);

        // Row 2: -.25, -1, -2X, 2x
        LinearLayout row2 = makeRow(context);
        row2.addView(makeCmdButton(context, "-.25", NativeCore.CMD_DECREASE_SMALL));
        row2.addView(makeCmdButton(context, "-1", NativeCore.CMD_DECREASE_LARGE));
        row2.addView(makeCmdButton(context, "-2X", NativeCore.CMD_DECREASE_BY_TWO));
        row2.addView(makePresetButton(context, "2x", 2.0f));
        panel.addView(row2);

        // Row 3: 4x, 8x, 16x, CM ON/OFF
        LinearLayout row3 = makeRow(context);
        row3.addView(makePresetButton(context, "4x", 4.0f));
        row3.addView(makePresetButton(context, "8x", 8.0f));
        row3.addView(makePresetButton(context, "16x", 16.0f));
        adBoostButton = new Button(context);
        styleControlButton(adBoostButton, "CM");
        adBoostButton.setMinHeight(0);
        adBoostButton.setMinWidth(0);
        adBoostButton.setPadding(dp(4), 0, dp(4), 0);
        adBoostButton.setContentDescription(context.getString(R.string.speed_cm_toggle_desc));
        adBoostButton.setOnClickListener(v -> {
            listener.onCommand(NativeCore.CMD_TOGGLE_AD_BOOST);
            restartAutoHide();
        });
        LinearLayout.LayoutParams cmLp = new LinearLayout.LayoutParams(0, dp(48), 1f);
        cmLp.leftMargin = dp(3);
        cmLp.rightMargin = dp(3);
        row3.addView(adBoostButton, cmLp);
        panel.addView(row3);

        statusText = new TextView(context);
        statusText.setTextColor(0xFFCCCCCC);
        statusText.setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f);
        statusText.setPadding(dp(4), dp(8), dp(4), 0);
        panel.addView(statusText, new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT));

        addView(panel, panelLayoutParams(computePanelWidth()));
    }

    @SuppressLint("RtlHardcoded")
    private LayoutParams hotspotLayoutParams() {
        LayoutParams lp = new LayoutParams(dp(HOTSPOT_SIZE_DP), dp(HOTSPOT_SIZE_DP), Gravity.TOP | Gravity.LEFT);
        lp.leftMargin = insetLeft;
        lp.topMargin = insetTop;
        return lp;
    }

    private int computePanelWidth() {
        int available = getWidth() > 0 ? getWidth() : getResources().getDisplayMetrics().widthPixels;
        int maxAllowed = available - insetLeft - dp(PANEL_X_DP * 2);
        int desired = dp(PANEL_WIDTH_DP);
        return maxAllowed > dp(180) ? Math.min(desired, maxAllowed) : desired;
    }

    @SuppressLint("RtlHardcoded")
    private LayoutParams panelLayoutParams(int widthPx) {
        lastPanelWidth = widthPx;
        LayoutParams lp = new LayoutParams(widthPx, LayoutParams.WRAP_CONTENT, Gravity.TOP | Gravity.LEFT);
        lp.leftMargin = insetLeft + dp(PANEL_X_DP);
        lp.topMargin = insetTop + dp(PANEL_Y_DP);
        return lp;
    }

    @Override
    protected void onSizeChanged(int w, int h, int oldw, int oldh) {
        super.onSizeChanged(w, h, oldw, oldh);
        int widthPx = computePanelWidth();
        if (widthPx != lastPanelWidth) {
            panel.setLayoutParams(panelLayoutParams(widthPx));
        }
    }

    public void setSafeInsets(int leftPx, int topPx) {
        int clampedLeft = Math.max(0, leftPx);
        int clampedTop = Math.max(0, topPx);
        if (this.insetLeft == clampedLeft && this.insetTop == clampedTop) {
            return;
        }
        this.insetLeft = clampedLeft;
        this.insetTop = clampedTop;
        hotspot.setLayoutParams(hotspotLayoutParams());
        panel.setLayoutParams(panelLayoutParams(computePanelWidth()));
    }

    public void updateState(
            float userRate,
            boolean adDetected,
            boolean adBoostEnabled,
            boolean connected,
            boolean hasVideo,
            int videoCount,
            String adReason,
            String error) {
        String safeReason = adReason != null ? adReason : "";
        String safeError = error != null ? error : "";
        if (hasRendered
                && Math.abs(lastUserRate - userRate) < 0.001f
                && lastAdDetected == adDetected
                && lastAdBoostEnabled == adBoostEnabled
                && lastConnected == connected
                && lastHasVideo == hasVideo
                && lastVideoCount == videoCount
                && lastAdReason.equals(safeReason)
                && lastError.equals(safeError)) {
            return;
        }
        hasRendered = true;
        lastUserRate = userRate;
        lastAdDetected = adDetected;
        lastAdBoostEnabled = adBoostEnabled;
        lastConnected = connected;
        lastHasVideo = hasVideo;
        lastVideoCount = videoCount;
        lastAdReason = safeReason;
        lastError = safeError;

        if (adDetected && adBoostEnabled) {
            speedText.setText(String.format(Locale.US, "通常 %.2fx  →  CM 16x", userRate));
        } else if (adDetected) {
            speedText.setText(String.format(Locale.US, "%.2fx  CM検出（自動倍速OFF）", userRate));
        } else {
            speedText.setText(String.format(Locale.US, "%.2fx", userRate));
        }

        if (adBoostButton != null) {
            adBoostButton.setText(adBoostEnabled ? "CM ON" : "CM OFF");
        }

        if (!connected) {
            statusText.setText("状態: 接続待ち");
        } else if (!safeError.trim().isEmpty()) {
            statusText.setText("エラー: " + safeError);
        } else if (adDetected) {
            statusText.setText("CM検出: " + (safeReason.isEmpty() ? "判定条件一致" : safeReason));
        } else if (hasVideo) {
            statusText.setText("動画検出: " + videoCount + "件");
        } else {
            statusText.setText("動画: 未検出");
        }
    }

    public boolean isPanelOpen() {
        return panelOpen;
    }

    public void hidePanel() {
        handler.removeCallbacks(hideRunnable);
        if (!panelOpen) {
            return;
        }
        panelOpen = false;
        panel.setVisibility(GONE);
        scrim.setVisibility(GONE);
        if (listener != null) {
            listener.onPanelVisibilityChanged(false);
        }
    }

    @Override
    protected void onDetachedFromWindow() {
        handler.removeCallbacks(hideRunnable);
        super.onDetachedFromWindow();
    }

    private void togglePanel() {
        if (panelOpen) {
            hidePanel();
        } else {
            panelOpen = true;
            scrim.setVisibility(VISIBLE);
            panel.setVisibility(VISIBLE);
            restartAutoHide();
            if (listener != null) {
                listener.onPanelVisibilityChanged(true);
            }
        }
    }

    private void restartAutoHide() {
        handler.removeCallbacks(hideRunnable);
        handler.postDelayed(hideRunnable, AUTO_HIDE_MS);
    }

    private LinearLayout makeRow(Context ctx) {
        LinearLayout row = new LinearLayout(ctx);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER);
        row.setPadding(0, dp(6), 0, 0);
        return row;
    }

    private Button makeCmdButton(Context ctx, String label, int cmd) {
        Button b = new Button(ctx);
        b.setText(label);
        styleControlButton(b, label);
        b.setMinHeight(0);
        b.setMinWidth(0);
        b.setPadding(dp(4), 0, dp(4), 0);
        b.setContentDescription(ctx.getString(R.string.speed_adjust_desc, label));
        b.setOnClickListener(v -> {
            listener.onCommand(cmd);
            restartAutoHide();
        });
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, dp(48), 1f);
        lp.leftMargin = dp(3);
        lp.rightMargin = dp(3);
        b.setLayoutParams(lp);
        return b;
    }

    private Button makePresetButton(Context ctx, String label, float rate) {
        Button b = new Button(ctx);
        b.setText(label);
        styleControlButton(b, label);
        b.setMinHeight(0);
        b.setMinWidth(0);
        b.setPadding(dp(4), 0, dp(4), 0);
        b.setContentDescription(ctx.getString(R.string.speed_set_desc, label));
        b.setOnClickListener(v -> {
            listener.onPresetRate(rate);
            restartAutoHide();
        });
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, dp(48), 1f);
        lp.leftMargin = dp(3);
        lp.rightMargin = dp(3);
        b.setLayoutParams(lp);
        return b;
    }

    private void styleControlButton(Button button, String label) {
        button.setTextColor(Color.WHITE);
        button.setAllCaps(false);
        button.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f);
        button.setTypeface(Typeface.DEFAULT_BOLD);
        GradientDrawable base = label.startsWith("+") ? plusBg
                : label.startsWith("-") ? minusBg
                : neutralBg;
        // Share immutable constant state safely per button instance.
        button.setBackground(base.getConstantState() != null ? base.getConstantState().newDrawable().mutate() : base);
    }

    private GradientDrawable makeButtonBg(int fillColor, int strokeColor) {
        GradientDrawable gd = new GradientDrawable();
        gd.setCornerRadius(dp(8));
        gd.setColor(fillColor);
        gd.setStroke(dp(1), strokeColor);
        return gd;
    }

    private int dp(int value) {
        return (int) (value * getResources().getDisplayMetrics().density);
    }
}
