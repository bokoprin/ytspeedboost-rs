(function () {
  'use strict';

  const MIN_RATE = 0.25;
  const MAX_RATE = 16.0;
  const DEFAULT_RATE = 1.0;
  const FALLBACK_INTERVAL_MS = 1500;
  const SETTINGS_GUARD_MS = 1500;
  const SETTINGS_SETTLE_MS = 150;
  const MAX_REJECTED_WRITES = 3;
  const PLAYER_SELECTORS = '#movie_player, .html5-video-player, ytm-player';
  const AD_QUICK_SELECTOR = '.ytp-ad-skip-button, .ytp-ad-skip-button-modern, .ytp-skip-ad-button, .ytp-ad-player-overlay, .ytp-ad-text';

  if (window.YTBoost && window.YTBoost.__installed) {
    if (window.__ytsbInit) {
      window.YTBoost.setUserRate(window.__ytsbInit.rate);
      window.YTBoost.setAdBoostEnabled(window.__ytsbInit.adBoost);
      window.__ytsbInit = null;
    } else {
      window.YTBoost.applyNow();
    }
    return;
  }

  function clampRate(rate) {
    const parsed = Number(rate);
    if (!Number.isFinite(parsed)) return DEFAULT_RATE;
    return Math.min(MAX_RATE, Math.max(MIN_RATE, Math.round(parsed / 0.25) * 0.25));
  }

  function isVideoPath(pathname) {
    if (!pathname) return false;
    return pathname === '/watch' || pathname.startsWith('/watch/') ||
      pathname === '/shorts' || pathname.startsWith('/shorts/') ||
      pathname === '/live' || pathname.startsWith('/live/') ||
      pathname.startsWith('/embed/');
  }

  function isElVisible(el) {
    if (!el || el.hidden || el.hasAttribute('hidden')) return false;
    if (typeof window.getComputedStyle === 'function') {
      const cs = window.getComputedStyle(el);
      if (cs.display === 'none' || cs.visibility === 'hidden' || cs.opacity === '0') {
        return false;
      }
    }
    if (typeof el.getBoundingClientRect === 'function') {
      const rect = el.getBoundingClientRect();
      return rect.width > 0 && rect.height > 0;
    }
    return el.offsetParent !== null;
  }

  function installPerfAndFullscreenStyle() {
    if (!document.head || document.getElementById('ytsb-core-style')) return;
    const style = document.createElement('style');
    style.id = 'ytsb-core-style';
    style.textContent =
      'ytm-cinematic-container-renderer, #cinematics { display: none !important; }' +
      'body.ytsb-faux-fullscreen { background: #000 !important; overflow: hidden !important; }' +
      'body.ytsb-faux-fullscreen #player-container-id,' +
      'body.ytsb-faux-fullscreen .player-container {' +
      '  display: block !important; position: fixed !important; inset: 0 !important;' +
      '  width: 100vw !important; height: 100vh !important; max-width: none !important;' +
      '  max-height: none !important; z-index: 10 !important;' +
      '}' +
      'body.ytsb-faux-fullscreen ytm-mobile-topbar-renderer,' +
      'body.ytsb-faux-fullscreen player-fullscreen-action-menu,' +
      'body.ytsb-faux-fullscreen .fullscreen-action-menu,' +
      'body.ytsb-faux-fullscreen .fullscreen-more-videos-endpoint,' +
      'body.ytsb-faux-fullscreen .fullscreen-watch-next-entrypoint-wrapper,' +
      'body.ytsb-faux-fullscreen ytm-fullscreen-related-videos-entry-point-view-model,' +
      'body.ytsb-faux-fullscreen ytm-feed-filter-chip-bar-renderer,' +
      'body.ytsb-faux-fullscreen #filter-chip-bar { display: none !important; }' +
      'body.ytsb-faux-fullscreen bottom-sheet-container {' +
      '  position: fixed !important;' +
      '  top: var(--ytsb-safe-top, 0px) !important;' +
      '  right: var(--ytsb-safe-right, 0px) !important;' +
      '  bottom: var(--ytsb-safe-bottom, 0px) !important;' +
      '  left: var(--ytsb-safe-left, 0px) !important;' +
      '  width: auto !important; height: auto !important;' +
      '  box-sizing: border-box !important; transform: none !important; z-index: 1000 !important;' +
      '}';
    document.head.appendChild(style);
  }

  function installFullscreenBridge() {
    if (window.YTBoostFullscreenSettings && window.YTBoostFullscreenSettings.__installed) {
      return window.YTBoostFullscreenSettings;
    }
    const ElementCtor = window.Element;
    if (!ElementCtor || !ElementCtor.prototype ||
        typeof ElementCtor.prototype.requestFullscreen !== 'function') {
      return null;
    }
    const originalRequestFullscreen = ElementCtor.prototype.requestFullscreen;
    const originalWebkitRequestFullscreen = typeof ElementCtor.prototype.webkitRequestFullscreen === 'function'
      ? ElementCtor.prototype.webkitRequestFullscreen
      : null;
    const originalExitFullscreen = typeof document.exitFullscreen === 'function'
      ? document.exitFullscreen
      : null;
    const originalWebkitExitFullscreen = typeof document.webkitExitFullscreen === 'function'
      ? document.webkitExitFullscreen
      : null;

    const state = {
      __installed: true,
      fauxFullscreen: false,
      target: null,
      overrideInstalled: false,
      ownDescriptor: null,
      settingsInteraction: false,
      settingsTimer: null,
      settleTimer: null,
      sheetWasVisible: false,
      sheetHiddenChecks: 0,
    };

    function getNative() {
      const host = window.YTBoostNative;
      return host && typeof host.enterFauxFullscreen === 'function' &&
        typeof host.exitFauxFullscreen === 'function' ? host : null;
    }

    function setSafeInsets(left, top, right, bottom) {
      const root = document.documentElement && document.documentElement.style;
      if (!root) return;
      const dpr = window.devicePixelRatio > 0 ? window.devicePixelRatio : 1;
      const norm = (v) => {
        const n = Number(v);
        return Number.isFinite(n) && n > 0 ? Math.round((n / dpr) * 100) / 100 : 0;
      };
      root.setProperty('--ytsb-safe-left', norm(left) + 'px');
      root.setProperty('--ytsb-safe-top', norm(top) + 'px');
      root.setProperty('--ytsb-safe-right', norm(right) + 'px');
      root.setProperty('--ytsb-safe-bottom', norm(bottom) + 'px');
    }

    function isPlayerTarget(el) {
      return Boolean(el && (el.id === 'player-container-id' ||
        (typeof el.matches === 'function' && el.matches('.player-container'))));
    }

    function findDescriptor(obj, prop) {
      let cur = obj;
      while (cur) {
        const d = Object.getOwnPropertyDescriptor(cur, prop);
        if (d) return d;
        cur = Object.getPrototypeOf(cur);
      }
      return null;
    }

    function dispatchChange(target) {
      if (typeof window.Event !== 'function') return false;
      const eventTarget = target && target.isConnected ? target : document;
      if (!eventTarget || typeof eventTarget.dispatchEvent !== 'function') return false;
      try {
        eventTarget.dispatchEvent(new window.Event('fullscreenchange', { bubbles: true, composed: true }));
        return true;
      } catch (_e) {
        return false;
      }
    }

    function installOverride(target) {
      if (state.overrideInstalled) {
        state.target = target;
        return true;
      }
      const desc = findDescriptor(document, 'fullscreenElement');
      if (!desc || typeof desc.get !== 'function') return false;
      try {
        state.ownDescriptor = Object.getOwnPropertyDescriptor(document, 'fullscreenElement') || null;
        state.target = target;
        Object.defineProperty(document, 'fullscreenElement', {
          configurable: true,
          enumerable: desc.enumerable,
          get() {
            if (state.fauxFullscreen && state.target && !state.settingsInteraction) {
              return state.target;
            }
            try {
              return desc.get.call(document);
            } catch (_e) {
              return null;
            }
          },
        });
        state.overrideInstalled = true;
        return true;
      } catch (_e) {
        state.ownDescriptor = null;
        state.target = null;
        return false;
      }
    }

    function restoreOverride() {
      if (!state.overrideInstalled) {
        state.target = null;
        return;
      }
      try {
        if (state.ownDescriptor) {
          Object.defineProperty(document, 'fullscreenElement', state.ownDescriptor);
        } else {
          delete document.fullscreenElement;
        }
      } catch (_e) {
        // Ignore if non-configurable after install.
      }
      state.ownDescriptor = null;
      state.overrideInstalled = false;
      state.target = null;
    }

    function clearSettingsGuard() {
      state.settingsInteraction = false;
      if (state.settingsTimer !== null) {
        clearTimeout(state.settingsTimer);
        state.settingsTimer = null;
      }
      if (state.settleTimer !== null) {
        clearTimeout(state.settleTimer);
        state.settleTimer = null;
      }
      state.sheetWasVisible = false;
      state.sheetHiddenChecks = 0;
    }

    function finishSettingsGuard() {
      const target = state.target;
      const resync = state.settingsInteraction && state.fauxFullscreen && target;
      clearSettingsGuard();
      if (resync) {
        dispatchChange(target);
      }
    }

    function hasVisibleSheet() {
      const sheets = document.querySelectorAll('bottom-sheet-container:not([hidden])');
      for (let i = 0; i < sheets.length; i += 1) {
        if (isElVisible(sheets[i])) return true;
      }
      return false;
    }

    function scheduleSettle() {
      if (state.settleTimer !== null) clearTimeout(state.settleTimer);
      state.settleTimer = setTimeout(() => {
        state.settleTimer = null;
        if (!state.settingsInteraction) return;
        if (hasVisibleSheet()) {
          state.sheetWasVisible = true;
          state.sheetHiddenChecks = 0;
          // Cancel initial fallback timer while sheet remains genuinely visible.
          if (state.settingsTimer !== null) {
            clearTimeout(state.settingsTimer);
            state.settingsTimer = null;
          }
        } else if (state.sheetWasVisible) {
          state.sheetHiddenChecks += 1;
          if (state.sheetHiddenChecks >= 2) {
            finishSettingsGuard();
            return;
          }
        }
        scheduleSettle();
      }, SETTINGS_SETTLE_MS);
    }

    function onPointerOrClick(ev) {
      if (!state.fauxFullscreen || !ev.target || typeof ev.target.closest !== 'function') return;
      if (!ev.target.closest('button.player-settings-icon,bottom-sheet-container')) return;
      state.settingsInteraction = true;
      state.sheetWasVisible = false;
      state.sheetHiddenChecks = 0;
      if (state.settingsTimer !== null) clearTimeout(state.settingsTimer);
      state.settingsTimer = setTimeout(() => {
        if (!hasVisibleSheet()) {
          finishSettingsGuard();
        } else {
          state.sheetWasVisible = true;
          state.settingsTimer = null;
          scheduleSettle();
        }
      }, SETTINGS_GUARD_MS);
      if (ev.type === 'click') scheduleSettle();
    }

    document.addEventListener('pointerdown', onPointerOrClick, true);
    document.addEventListener('click', onPointerOrClick, true);

    function enter(target) {
      const native = getNative();
      if (!native || !document.body || state.fauxFullscreen) return state.fauxFullscreen;
      if (!installOverride(target)) return false;
      document.body.classList.add('ytsb-faux-fullscreen');
      state.fauxFullscreen = true;
      try {
        native.enterFauxFullscreen();
        dispatchChange(target);
        return true;
      } catch (_e) {
        state.fauxFullscreen = false;
        document.body.classList.remove('ytsb-faux-fullscreen');
        restoreOverride();
        return false;
      }
    }

    function exit(notifyNative) {
      const target = state.target;
      const wasActive = state.fauxFullscreen ||
        Boolean(document.body && document.body.classList.contains('ytsb-faux-fullscreen'));
      if (document.body) document.body.classList.remove('ytsb-faux-fullscreen');
      state.fauxFullscreen = false;
      clearSettingsGuard();
      setSafeInsets(0, 0, 0, 0);
      if (wasActive) dispatchChange(target);
      restoreOverride();
      if (notifyNative) {
        const native = getNative();
        if (native) {
          try { native.exitFauxFullscreen(); } catch (_e) {}
        }
      }
      return wasActive;
    }

    function handleRequestFullscreen(el, originalFn, args) {
      if (!isPlayerTarget(el)) {
        // Exit faux fullscreen first so mixed transitions never strand faux CSS state.
        if (state.fauxFullscreen) exit(true);
        return originalFn.apply(el, args);
      }
      if (!document.body || !getNative()) {
        return originalFn.apply(el, args);
      }
      const ok = state.fauxFullscreen ? exit(true) : enter(el);
      return ok ? Promise.resolve() : originalFn.apply(el, args);
    }

    ElementCtor.prototype.requestFullscreen = function () {
      return handleRequestFullscreen(this, originalRequestFullscreen, arguments);
    };

    if (originalWebkitRequestFullscreen) {
      ElementCtor.prototype.webkitRequestFullscreen = function () {
        return handleRequestFullscreen(this, originalWebkitRequestFullscreen, arguments);
      };
    }

    if (originalExitFullscreen) {
      document.exitFullscreen = function () {
        if (state.fauxFullscreen) {
          exit(true);
          return Promise.resolve();
        }
        return originalExitFullscreen.apply(this, arguments);
      };
    }

    if (originalWebkitExitFullscreen) {
      document.webkitExitFullscreen = function () {
        if (state.fauxFullscreen) {
          exit(true);
          return;
        }
        return originalWebkitExitFullscreen.apply(this, arguments);
      };
    }

    state.setSafeInsets = setSafeInsets;
    state.exitFauxFromNative = () => exit(false);
    state.exitFauxFullscreen = () => exit(true);
    state.checkSpaExit = () => {
      if (state.fauxFullscreen && !isVideoPath(window.location.pathname)) {
        exit(true);
      }
    };
    window.YTBoostFullscreenSettings = state;
    return state;
  }

  function detectAdFast(player) {
    if (!player) return { detected: false, reason: '' };
    if (player.classList && player.classList.contains('ad-showing')) {
      return { detected: true, reason: 'player.ad-showing' };
    }
    if (player.classList && player.classList.contains('ad-interrupting')) {
      return { detected: true, reason: 'player.ad-interrupting' };
    }
    if (typeof player.querySelectorAll !== 'function') {
      return { detected: false, reason: '' };
    }
    const nodes = player.querySelectorAll(AD_QUICK_SELECTOR);
    for (let i = 0; i < nodes.length; i += 1) {
      if (isElVisible(nodes[i])) {
        const cls = nodes[i].className ? String(nodes[i].className).split(' ')[0] : 'ad-overlay';
        return { detected: true, reason: cls || 'ad-overlay' };
      }
    }
    return { detected: false, reason: '' };
  }

  const init = window.__ytsbInit || null;
  window.__ytsbInit = null;

  const controller = {
    __installed: true,
    userRate: init && Number.isFinite(init.rate) ? clampRate(init.rate) : DEFAULT_RATE,
    adBoostEnabled: init ? Boolean(init.adBoost) : true,
    effectiveRate: DEFAULT_RATE,
    isAd: false,
    adReason: '',
    hasVideo: false,
    videoCount: 0,
    lastError: '',
    boundVideo: null,
    playerObserver: null,
    observedPlayer: null,
    intervalId: null,
    lastSig: '',
    lastWriteKey: '',
    rejectedWrites: 0,
    onVideoEvent: null,

    setUserRate(rate) {
      this.userRate = clampRate(rate);
      this.rejectedWrites = 0;
      this.applyNow();
    },

    setAdBoostEnabled(enabled) {
      this.adBoostEnabled = Boolean(enabled);
      this.rejectedWrites = 0;
      this.applyNow();
    },

    findVideo(player) {
      if (this.boundVideo && this.boundVideo.isConnected) {
        return this.boundVideo;
      }
      if (player && typeof player.querySelector === 'function') {
        const v = player.querySelector('video');
        if (v) return v;
      }
      return document.querySelector('video') || null;
    },

    findPlayer() {
      if (this.observedPlayer && this.observedPlayer.isConnected) {
        return this.observedPlayer;
      }
      return document.querySelector(PLAYER_SELECTORS) || null;
    },

    bindVideo(video) {
      if (video === this.boundVideo) return;
      if (this.boundVideo && this.onVideoEvent) {
        this.boundVideo.removeEventListener('play', this.onVideoEvent);
        this.boundVideo.removeEventListener('playing', this.onVideoEvent);
        this.boundVideo.removeEventListener('loadedmetadata', this.onVideoEvent);
        this.boundVideo.removeEventListener('ratechange', this.onVideoEvent);
        this.boundVideo.removeEventListener('durationchange', this.onVideoEvent);
        this.boundVideo.removeEventListener('emptied', this.onVideoEvent);
      }
      this.boundVideo = video;
      this.rejectedWrites = 0;
      this.lastWriteKey = '';
      if (!video) return;
      if (!this.onVideoEvent) {
        this.onVideoEvent = () => this.applyNow();
      }
      video.addEventListener('play', this.onVideoEvent);
      video.addEventListener('playing', this.onVideoEvent);
      video.addEventListener('loadedmetadata', this.onVideoEvent);
      video.addEventListener('ratechange', this.onVideoEvent);
      video.addEventListener('durationchange', this.onVideoEvent);
      video.addEventListener('emptied', this.onVideoEvent);
    },

    bindPlayerObserver(player) {
      if (player === this.observedPlayer) return;
      if (this.playerObserver) {
        this.playerObserver.disconnect();
        this.playerObserver = null;
      }
      this.observedPlayer = player;
      if (!player || typeof MutationObserver !== 'function') return;
      this.playerObserver = new MutationObserver(() => this.applyNow());
      // Non-subtree class observer only: zero layout thrashing on low-end devices.
      this.playerObserver.observe(player, {
        attributes: true,
        attributeFilter: ['class'],
        subtree: false,
      });
    },

    applyNow() {
      if (document.hidden) return;
      const player = this.findPlayer();
      const video = this.findVideo(player);
      this.bindPlayerObserver(player);
      this.bindVideo(video);

      const ad = detectAdFast(player);
      const isAd = ad.detected;
      const adReason = ad.reason;
      const desired = isAd && this.adBoostEnabled ? MAX_RATE : this.userRate;
      const hasVideo = Boolean(video);
      const videoCount = hasVideo ? document.getElementsByTagName('video').length : 0;
      let lastError = '';

      this.isAd = isAd;
      this.adReason = adReason;
      this.hasVideo = hasVideo;
      this.videoCount = videoCount;
      this.effectiveRate = desired;

      if (video) {
        const key = String(desired);
        if (key !== this.lastWriteKey) {
          this.lastWriteKey = key;
          this.rejectedWrites = 0;
        }
        if (this.rejectedWrites < MAX_REJECTED_WRITES) {
          if (Math.abs(video.playbackRate - desired) > 0.001) {
            try {
              video.playbackRate = desired;
              if (Math.abs(video.playbackRate - desired) > 0.001) {
                this.rejectedWrites += 1;
              } else {
                this.rejectedWrites = 0;
              }
            } catch (e) {
              this.rejectedWrites += 1;
              lastError = e && e.message ? String(e.message) : String(e);
            }
          }
          if (Math.abs(video.defaultPlaybackRate - desired) > 0.001) {
            try { video.defaultPlaybackRate = desired; } catch (_e) {}
          }
        }
      }
      this.lastError = lastError;

      const sig = desired + '|' + (isAd ? '1' : '0') + '|' + (hasVideo ? '1' : '0') +
        '|' + videoCount + '|' + adReason + '|' + lastError;
      if (sig !== this.lastSig) {
        this.lastSig = sig;
        const native = window.YTBoostNative;
        if (native && typeof native.onState === 'function') {
          try { native.onState(isAd, hasVideo, videoCount, adReason, lastError); } catch (_e) {}
        }
      }
    },

    onNavigate() {
      if (window.YTBoostFullscreenSettings && typeof window.YTBoostFullscreenSettings.checkSpaExit === 'function') {
        window.YTBoostFullscreenSettings.checkSpaExit();
      }
      this.bindPlayerObserver(null);
      this.bindVideo(null);
      this.rejectedWrites = 0;
      this.applyNow();
    },

    start() {
      if (this.intervalId === null) {
        this.intervalId = setInterval(() => {
          if (document.hidden) return;
          if (!isVideoPath(window.location.pathname) && !(this.boundVideo && this.boundVideo.isConnected)) {
            return;
          }
          this.applyNow();
        }, FALLBACK_INTERVAL_MS);
      }
      document.addEventListener('yt-navigate-finish', () => this.onNavigate());
      window.addEventListener('popstate', () => this.onNavigate());
      document.addEventListener('visibilitychange', () => {
        if (!document.hidden) this.applyNow();
      });
    },
  };

  window.YTBoost = controller;
  installPerfAndFullscreenStyle();
  installFullscreenBridge();
  controller.start();
  controller.applyNow();
})();
