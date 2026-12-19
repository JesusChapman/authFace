import { Extension } from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import Cairo from 'gi://cairo';
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';

const STATUS_FILENAME = 'face-auth-status';
const RESULT_SHOW_MS = 1900;
const STALE_SCAN_MS = 10000;
const FRAME_INTERVAL_MS = 16; // ~60 FPS while active
const RETRY_SHAKE_MS = 520;
const FAIL_SHAKE_MS = 540;
const OK_MORPH_MS = 520;
const GLYPH_SIZE = 44;

// GNOME session modes where the lock/unlock UI is active.
const LOCKED_MODES = ['unlock-dialog', 'lock-screen'];

const TRANSLATIONS = {
    en: {
        scanning: 'Looking for face…',
        retry: 'Face not recognized, try again…',
        ok: 'Face recognized',
        fail: 'Face not recognized',
    },
    es: {
        scanning: 'Mire la cámara para autenticar…',
        retry: 'Rostro no reconocido, reintente…',
        ok: 'Rostro reconocido',
        fail: 'Rostro no reconocido',
    },
    pt: {
        scanning: 'Olhe para a câmera para autenticar…',
        retry: 'Rosto não reconhecido, tente novamente…',
        ok: 'Rosto reconhecido',
        fail: 'Rosto não reconhecido',
    },
    zh: {
        scanning: '请看向摄像头以验证…',
        retry: '未识别到人脸，请重试…',
        ok: '人脸已识别',
        fail: '未识别到人脸',
    },
    ru: {
        scanning: 'Посмотрите на камеру…',
        retry: 'Лицо не распознано, повторите…',
        ok: 'Лицо распознано',
        fail: 'Лицо не распознано',
    },
    fr: {
        scanning: 'Regardez la caméra…',
        retry: 'Visage non reconnu, réessayez…',
        ok: 'Visage reconnu',
        fail: 'Visage non reconnu',
    },
};

function detectStrings() {
    for (const lang of GLib.get_language_names()) {
        const primary = lang.split(/[_.\-@]/)[0].toLowerCase();
        if (Object.prototype.hasOwnProperty.call(TRANSLATIONS, primary))
            return TRANSLATIONS[primary];
    }
    return TRANSLATIONS.en;
}

function clamp(v, lo, hi) {
    return Math.max(lo, Math.min(hi, v));
}

function lerp(a, b, t) {
    return a + (b - a) * t;
}

function lerpColor(c1, c2, t) {
    return [
        lerp(c1[0], c2[0], t),
        lerp(c1[1], c2[1], t),
        lerp(c1[2], c2[2], t),
    ];
}

function easeOutCubic(t) {
    const x = clamp(t, 0, 1);
    return 1 - Math.pow(1 - x, 3);
}

// GNOME HIG palette colors (0..1 RGB)
const COLOR_BLUE = [0.384, 0.627, 0.918];   // Blue 2  #62a0ea
const COLOR_BLUE_LT = [0.600, 0.757, 0.945]; // Blue 1  #99c1f1
const COLOR_GREEN = [0.341, 0.890, 0.537];  // Green 2 #57e389
const COLOR_RED = [0.965, 0.380, 0.318];    // Red 1   #f66151
const COLOR_RED_BRT = [1.0, 0.52, 0.46];
const COLOR_WHITE = [1.0, 1.0, 1.0];

function pillStyle(borderRgba) {
    return `
        background-color: rgba(24, 24, 28, 0.80);
        border-radius: 22px;
        border: 1px solid ${borderRgba};
        padding: 10px 20px 10px 14px;
        box-shadow: 0 8px 24px rgba(0, 0, 0, 0.38);
    `;
}

export default class AuthFaceScanIndicator extends Extension {
    enable() {
        this._strings = detectStrings();
        this._monitor = null;
        this._monitorChangedId = null;
        this._hideTimeoutId = null;
        this._staleTimeoutId = null;
        this._animTimeoutId = null;

        this._state = 'idle'; // 'idle' | 'scanning' | 'retry' | 'ok' | 'fail'
        this._stateStartUs = 0;
        this._scanOriginUs = 0;
        this._lastRawStatus = null;

        this._glyph = new St.DrawingArea({
            width: GLYPH_SIZE,
            height: GLYPH_SIZE,
            reactive: false,
            y_align: Clutter.ActorAlign.CENTER,
        });
        this._repaintId = this._glyph.connect('repaint', area => this._drawGlyph(area));

        this._label = new St.Label({
            text: '',
            y_align: Clutter.ActorAlign.CENTER,
            style: 'font-size: 15px; font-weight: 600; color: #ffffff;',
        });

        this._box = new St.BoxLayout({
            reactive: false,
            style: 'spacing: 12px;',
            x_align: Clutter.ActorAlign.CENTER,
            y_align: Clutter.ActorAlign.CENTER,
        });
        this._box.add_child(this._glyph);
        this._box.add_child(this._label);

        this._actor = new St.Bin({
            reactive: false,
            visible: false,
            pivot_point: new Clutter.Point({ x: 0.5, y: 0.5 }),
            style: pillStyle('rgba(255, 255, 255, 0.16)'),
        });
        this._actor.set_child(this._box);

        Main.uiGroup.add_child(this._actor);

        this._notifyId = this._actor.connect('notify::size', () => this._place());
        this._monitorsId = Main.layoutManager.connect('monitors-changed', () => this._place());
        this._modeId = Main.sessionMode.connect('updated', () => this._onModeChanged());

        this._place();
        this._onModeChanged();
    }

    disable() {
        this._stopWatching();
        this._stopAnimLoop();
        this._clearHideTimeout();
        this._clearStaleTimeout();

        if (this._modeId) {
            Main.sessionMode.disconnect(this._modeId);
            this._modeId = null;
        }
        if (this._monitorsId) {
            Main.layoutManager.disconnect(this._monitorsId);
            this._monitorsId = null;
        }
        if (this._glyph && this._repaintId) {
            this._glyph.disconnect(this._repaintId);
            this._repaintId = null;
        }
        if (this._actor) {
            if (this._notifyId) {
                this._actor.disconnect(this._notifyId);
                this._notifyId = null;
            }
            this._actor.remove_all_transitions();
            Main.uiGroup.remove_child(this._actor);
            this._actor.destroy();
            this._actor = null;
        }
        this._glyph = null;
        this._label = null;
        this._box = null;
        this._state = 'idle';
        this._lastRawStatus = null;
    }

    _animationsEnabled() {
        try {
            return St.Settings.get().enable_animations;
        } catch (_e) {
            return true;
        }
    }

    _isLocked() {
        return Main.sessionMode && LOCKED_MODES.includes(Main.sessionMode.currentMode);
    }

    _statusPath() {
        return GLib.build_filenamev([GLib.get_user_runtime_dir(), STATUS_FILENAME]);
    }

    _startWatching() {
        if (this._monitor)
            return;
        try {
            const file = Gio.File.new_for_path(this._statusPath());
            this._monitor = file.monitor_file(Gio.FileMonitorFlags.NONE, null);
            this._monitorChangedId = this._monitor.connect('changed', () => this._onStatusChanged());
        } catch (e) {
            logError(e, 'authFace: could not watch scan status file');
            this._monitor = null;
            return;
        }
        this._onStatusChanged();
    }

    _stopWatching() {
        if (this._monitorChangedId && this._monitor) {
            this._monitor.disconnect(this._monitorChangedId);
            this._monitorChangedId = null;
        }
        if (this._monitor) {
            this._monitor.cancel();
            this._monitor = null;
        }
    }

    _readStatus() {
        try {
            const [ok, contents] = GLib.file_get_contents(this._statusPath());
            if (!ok || contents === null || contents.length === 0)
                return null;
            return new TextDecoder().decode(contents).trim();
        } catch (_e) {
            return null;
        }
    }

    _unlinkStatus() {
        try {
            Gio.File.new_for_path(this._statusPath()).delete(null);
        } catch (_e) {
            /* already gone */
        }
    }

    _onModeChanged() {
        if (this._isLocked()) {
            this._startWatching();
        } else {
            this._stopWatching();
            this._hideImmediate();
            this._unlinkStatus();
        }
    }

    _onStatusChanged() {
        if (!this._isLocked()) {
            this._hideImmediate();
            return;
        }

        const raw = this._readStatus();
        if (raw === null) {
            this._hideAnimated();
            return;
        }
        if (raw === this._lastRawStatus && this._actor && this._actor.visible)
            return;
        this._lastRawStatus = raw;

        if (raw === 'scanning') {
            this._enterScanning();
        } else if (raw === 'retry' || raw.startsWith('retry:')) {
            this._enterRetry();
        } else if (raw === 'ok') {
            this._enterResult(true);
        } else if (raw === 'fail') {
            this._enterResult(false);
        }
    }

    _presentPill() {
        if (!this._actor)
            return;
        const wasVisible = this._actor.visible;
        this._actor.remove_all_transitions();
        this._actor.visible = true;
        this._place();

        if (!wasVisible && this._animationsEnabled()) {
            this._actor.opacity = 0;
            this._actor.scale_x = 0.86;
            this._actor.scale_y = 0.86;
            this._actor.ease({
                opacity: 255,
                scale_x: 1.0,
                scale_y: 1.0,
                duration: 240,
                mode: Clutter.AnimationMode.EASE_OUT_BACK,
            });
        } else {
            this._actor.opacity = 255;
            this._actor.scale_x = 1.0;
            this._actor.scale_y = 1.0;
        }
    }

    _enterScanning() {
        const now = GLib.get_monotonic_time();
        this._clearHideTimeout();
        this._state = 'scanning';
        this._stateStartUs = now;
        this._scanOriginUs = now;

        this._label.set_text(this._strings.scanning);
        this._actor.set_style(pillStyle('rgba(98, 160, 234, 0.42)'));
        this._presentPill();
        this._armStaleTimeout();
        this._startAnimLoop();
        this._glyph.queue_repaint();
    }

    _enterRetry() {
        const now = GLib.get_monotonic_time();
        this._clearHideTimeout();
        this._state = 'retry';
        this._stateStartUs = now;
        if (this._scanOriginUs === 0)
            this._scanOriginUs = now;

        this._label.set_text(this._strings.retry);
        this._actor.set_style(pillStyle('rgba(246, 97, 81, 0.55)'));
        this._presentPill();
        this._armStaleTimeout();
        this._startAnimLoop();
        this._glyph.queue_repaint();
    }

    _enterResult(success) {
        const now = GLib.get_monotonic_time();
        this._clearStaleTimeout();
        this._state = success ? 'ok' : 'fail';
        this._stateStartUs = now;

        this._label.set_text(success ? this._strings.ok : this._strings.fail);
        this._actor.set_style(pillStyle(
            success ? 'rgba(87, 227, 137, 0.55)' : 'rgba(246, 97, 81, 0.65)'
        ));
        this._presentPill();

        if (this._animationsEnabled()) {
            this._startAnimLoop();
        } else {
            this._stopAnimLoop();
        }
        this._glyph.queue_repaint();

        this._clearHideTimeout();
        this._hideTimeoutId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, RESULT_SHOW_MS, () => {
            this._hideTimeoutId = null;
            this._hideAnimated();
            this._unlinkStatus();
            return GLib.SOURCE_REMOVE;
        });
    }

    _armStaleTimeout() {
        this._clearStaleTimeout();
        this._staleTimeoutId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, STALE_SCAN_MS, () => {
            this._staleTimeoutId = null;
            const cur = this._readStatus();
            if (cur === 'scanning' || (cur && cur.startsWith('retry'))) {
                this._unlinkStatus();
                this._hideAnimated();
            }
            return GLib.SOURCE_REMOVE;
        });
    }

    _startAnimLoop() {
        if (!this._animationsEnabled())
            return;
        if (this._animTimeoutId !== null)
            return;

        this._animTimeoutId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, FRAME_INTERVAL_MS, () => {
            if (!this._actor || !this._actor.visible || !this._glyph) {
                this._animTimeoutId = null;
                return GLib.SOURCE_REMOVE;
            }

            const elapsedMs = (GLib.get_monotonic_time() - this._stateStartUs) / 1000;

            // After retry shake completes, glide smoothly back into scanning visuals.
            if (this._state === 'retry' && elapsedMs >= RETRY_SHAKE_MS) {
                this._state = 'scanning';
                this._stateStartUs = GLib.get_monotonic_time();
                this._actor.set_style(pillStyle('rgba(98, 160, 234, 0.42)'));
            }

            this._glyph.queue_repaint();

            // Stop 60fps loop once terminal result animation has settled (0% idle CPU).
            if (this._state === 'ok' && elapsedMs >= OK_MORPH_MS + 140) {
                this._animTimeoutId = null;
                return GLib.SOURCE_REMOVE;
            }
            if (this._state === 'fail' && elapsedMs >= FAIL_SHAKE_MS + 140) {
                this._animTimeoutId = null;
                return GLib.SOURCE_REMOVE;
            }

            return GLib.SOURCE_CONTINUE;
        });
    }

    _stopAnimLoop() {
        if (this._animTimeoutId !== null) {
            GLib.source_remove(this._animTimeoutId);
            this._animTimeoutId = null;
        }
    }

    _hideAnimated() {
        this._stopAnimLoop();
        this._clearHideTimeout();
        this._clearStaleTimeout();
        this._state = 'idle';
        this._lastRawStatus = null;

        if (!this._actor || !this._actor.visible)
            return;

        if (this._animationsEnabled()) {
            this._actor.remove_all_transitions();
            this._actor.ease({
                opacity: 0,
                scale_x: 0.92,
                scale_y: 0.92,
                duration: 180,
                mode: Clutter.AnimationMode.EASE_OUT_QUAD,
                onComplete: () => {
                    if (this._actor && this._state === 'idle')
                        this._actor.visible = false;
                },
            });
        } else {
            this._actor.visible = false;
        }
    }

    _hideImmediate() {
        this._stopAnimLoop();
        this._clearHideTimeout();
        this._clearStaleTimeout();
        this._state = 'idle';
        this._lastRawStatus = null;
        if (this._actor) {
            this._actor.remove_all_transitions();
            this._actor.visible = false;
            this._actor.opacity = 255;
            this._actor.scale_x = 1.0;
            this._actor.scale_y = 1.0;
        }
    }

    _clearHideTimeout() {
        if (this._hideTimeoutId !== null) {
            GLib.source_remove(this._hideTimeoutId);
            this._hideTimeoutId = null;
        }
    }

    _clearStaleTimeout() {
        if (this._staleTimeoutId !== null) {
            GLib.source_remove(this._staleTimeoutId);
            this._staleTimeoutId = null;
        }
    }

    _place() {
        const monitor = Main.layoutManager.primaryMonitor;
        if (!monitor || !this._actor)
            return;
        const width = this._actor.width;
        this._actor.x = monitor.x + Math.max(0, Math.floor((monitor.width - width) / 2));
        this._actor.y = monitor.y + 28;
    }

    // ---- Apple Face ID-inspired Cairo Vector Renderer ----

    _drawGlyph(area) {
        const cr = area.get_context();
        const [surfaceW, surfaceH] = area.get_surface_size();
        const size = Math.min(surfaceW, surfaceH);

        try {
            cr.setOperator(Cairo.Operator.CLEAR);
            cr.paint();
            cr.setOperator(Cairo.Operator.OVER);

            if (size <= 0 || this._state === 'idle')
                return;

            // Normalize to a 64x64 logical canvas centered on (32, 32).
            cr.translate((surfaceW - size) / 2, (surfaceH - size) / 2);
            cr.scale(size / 64, size / 64);
            cr.setLineCap(Cairo.LineCap.ROUND);
            cr.setLineJoin(Cairo.LineJoin.ROUND);

            const animated = this._animationsEnabled();
            const now = GLib.get_monotonic_time();
            const stateSec = animated ? (now - this._stateStartUs) / 1_000_000 : 10.0;
            const scanSec = animated ? (now - this._scanOriginUs) / 1_000_000 : 0.0;

            if (this._state === 'scanning') {
                this._drawScanningFrame(cr, scanSec, animated);
            } else if (this._state === 'retry') {
                const p = animated ? clamp(stateSec / (RETRY_SHAKE_MS / 1000), 0, 1) : 1;
                this._drawShakeFrame(cr, p, false);
            } else if (this._state === 'fail') {
                const p = animated ? clamp(stateSec / (FAIL_SHAKE_MS / 1000), 0, 1) : 1;
                this._drawShakeFrame(cr, p, true);
            } else if (this._state === 'ok') {
                const p = animated ? clamp(stateSec / (OK_MORPH_MS / 1000), 0, 1) : 1;
                this._drawSuccessMorph(cr, p);
            }
        } finally {
            cr.$dispose();
        }
    }

    _drawScanningFrame(cr, t, animated) {
        const breathe = animated ? 1 + 0.035 * Math.sin(t * 2.9) : 1;
        const lookX = animated ? Math.sin(t * 2.1) * 1.9 : 0;
        const lookY = animated ? Math.sin(t * 1.45 + 0.7) * 1.1 : 0;

        // Occasional natural eye blink every ~2.4 seconds.
        let eyeScaleY = 1.0;
        if (animated) {
            const cycle = t % 2.4;
            if (cycle > 2.22) {
                const bp = (cycle - 2.22) / 0.18; // 0..1
                eyeScaleY = Math.max(0.14, Math.abs(Math.cos(bp * Math.PI)));
            }
        }

        // Translucent sweeping IR scan bar clipped inside the rounded frame.
        if (animated) {
            cr.save();
            this._roundedRectPath(cr, 12, 12, 40, 40, 10);
            cr.clip();

            const sweepPhase = (Math.sin(t * 2.6 - Math.PI / 2) + 1) / 2; // 0..1
            const scanY = lerp(15, 49, sweepPhase);
            const grad = new Cairo.LinearGradient(0, scanY - 11, 0, scanY + 11);
            grad.addColorStopRGBA(0.0, COLOR_BLUE_LT[0], COLOR_BLUE_LT[1], COLOR_BLUE_LT[2], 0.0);
            grad.addColorStopRGBA(0.5, COLOR_BLUE_LT[0], COLOR_BLUE_LT[1], COLOR_BLUE_LT[2], 0.30);
            grad.addColorStopRGBA(1.0, COLOR_BLUE_LT[0], COLOR_BLUE_LT[1], COLOR_BLUE_LT[2], 0.0);
            cr.setSource(grad);
            cr.rectangle(12, scanY - 11, 40, 22);
            cr.fill();

            cr.setSourceRGBA(COLOR_BLUE_LT[0], COLOR_BLUE_LT[1], COLOR_BLUE_LT[2], 0.75);
            cr.setLineWidth(1.5);
            cr.moveTo(14, scanY);
            cr.lineTo(50, scanY);
            cr.stroke();
            cr.restore();
        }

        // Breathing 4-corner Face ID brackets
        cr.save();
        cr.translate(32, 32);
        cr.scale(breathe, breathe);
        cr.translate(-32, -32);
        this._drawCornerBrackets(cr, COLOR_BLUE, 1.0, 4.0);
        cr.restore();

        // Expressive Face ID eyes + nose + smile
        cr.save();
        cr.translate(lookX, lookY);
        this._drawFaceFeatures(cr, COLOR_WHITE, 1.0, eyeScaleY, 1.0);
        cr.restore();
    }

    _drawShakeFrame(cr, p, isFinalFail) {
        // Damped sinusoidal horizontal head shake (3 oscillations like Apple Face ID).
        const osc = isFinalFail ? 5.0 : 4.0;
        const decay = Math.pow(1 - p, 1.15);
        const frameShake = Math.sin(p * Math.PI * osc) * decay * (isFinalFail ? 4.8 : 3.6);
        // Inner face shakes slightly further with subtle phase lead for tactile depth.
        const faceShake = Math.sin(p * Math.PI * osc + 0.35) * decay * (isFinalFail ? 7.2 : 5.4);

        // Two crisp red blinks during the shake.
        const blinkPulse = 0.5 + 0.5 * Math.sin(p * Math.PI * 4);
        const redColor = lerpColor(COLOR_RED, COLOR_RED_BRT, blinkPulse * (1 - p));
        const frameColor = isFinalFail
            ? redColor
            : lerpColor(redColor, COLOR_BLUE, easeOutCubic(p));
        const faceColor = isFinalFail
            ? lerpColor(COLOR_RED_BRT, COLOR_WHITE, easeOutCubic(p) * 0.25)
            : lerpColor(redColor, COLOR_WHITE, easeOutCubic(p));

        // Smile flattens / slightly frowns during rejection.
        const smileMood = isFinalFail ? lerp(1.0, -0.35, easeOutCubic(Math.min(p * 2.2, 1))) : 0.1;

        cr.save();
        cr.translate(frameShake, 0);
        this._drawCornerBrackets(cr, frameColor, 1.0, 4.0);
        cr.restore();

        cr.save();
        cr.translate(faceShake, 0);
        this._drawFaceFeatures(cr, faceColor, 1.0, 1.0, smileMood);
        cr.restore();
    }

    _drawSuccessMorph(cr, p) {
        const morph = easeOutCubic(clamp(p / 0.72, 0, 1));
        const color = lerpColor(COLOR_BLUE, COLOR_GREEN, morph);

        // Subtle celebratory pop scale (1.0 -> 1.08 -> 1.0)
        const pop = p < 0.5
            ? lerp(1.0, 1.08, easeOutCubic(p / 0.5))
            : lerp(1.08, 1.0, easeOutCubic((p - 0.5) / 0.5));

        // Faint expanding green halo ripple
        if (p > 0.1 && p < 0.95) {
            const rp = (p - 0.1) / 0.85;
            const haloR = lerp(21, 30, easeOutCubic(rp));
            const haloA = (1 - rp) * 0.38;
            cr.setSourceRGBA(COLOR_GREEN[0], COLOR_GREEN[1], COLOR_GREEN[2], haloA);
            cr.setLineWidth(2.0);
            cr.arc(32, 32, haloR, 0, Math.PI * 2);
            cr.stroke();
        }

        cr.save();
        cr.translate(32, 32);
        cr.scale(pop, pop);
        cr.translate(-32, -32);

        // 1. Corner brackets smoothly close & round into a full circle.
        if (morph < 0.98) {
            this._drawMorphingRing(cr, color, morph, 4.0);
        } else {
            cr.setSourceRGBA(color[0], color[1], color[2], 1.0);
            cr.setLineWidth(4.0);
            cr.arc(32, 32, 21, 0, Math.PI * 2);
            cr.stroke();
        }

        // 2. Face features fade & shrink out in the first 35%.
        if (p < 0.38) {
            const fp = p / 0.38;
            const alpha = 1 - easeOutCubic(fp);
            const fScale = lerp(1.0, 0.72, easeOutCubic(fp));
            cr.save();
            cr.translate(32, 32);
            cr.scale(fScale, fScale);
            cr.translate(-32, -32);
            this._drawFaceFeatures(cr, COLOR_WHITE, alpha, 1.0, 1.2);
            cr.restore();
        }

        // 3. Crisp checkmark draws stroke-by-stroke from 24% -> 88%.
        if (p > 0.22) {
            const cp = easeOutCubic(clamp((p - 0.22) / 0.64, 0, 1));
            this._drawCheckmark(cr, COLOR_GREEN, cp, 4.4);
        }

        cr.restore();
    }

    _roundedRectPath(cr, x, y, w, h, r) {
        cr.newPath();
        cr.arc(x + w - r, y + r, r, -Math.PI / 2, 0);
        cr.arc(x + w - r, y + h - r, r, 0, Math.PI / 2);
        cr.arc(x + r, y + h - r, r, Math.PI / 2, Math.PI);
        cr.arc(x + r, y + r, r, Math.PI, Math.PI * 1.5);
        cr.closePath();
    }

    _drawCornerBrackets(cr, rgb, alpha, lineWidth) {
        cr.setSourceRGBA(rgb[0], rgb[1], rgb[2], alpha);
        cr.setLineWidth(lineWidth);

        const pad = 11;
        const end = 64 - pad; // 53
        const arm = 10.5;
        const r = 7.5;

        // Top-left
        cr.newPath();
        cr.moveTo(pad, pad + arm);
        cr.lineTo(pad, pad + r);
        cr.arc(pad + r, pad + r, r, Math.PI, Math.PI * 1.5);
        cr.lineTo(pad + arm, pad);
        cr.stroke();

        // Top-right
        cr.newPath();
        cr.moveTo(end - arm, pad);
        cr.lineTo(end - r, pad);
        cr.arc(end - r, pad + r, r, -Math.PI / 2, 0);
        cr.lineTo(end, pad + arm);
        cr.stroke();

        // Bottom-right
        cr.newPath();
        cr.moveTo(end, end - arm);
        cr.lineTo(end, end - r);
        cr.arc(end - r, end - r, r, 0, Math.PI / 2);
        cr.lineTo(end - arm, end);
        cr.stroke();

        // Bottom-left
        cr.newPath();
        cr.moveTo(pad + arm, end);
        cr.lineTo(pad + r, end);
        cr.arc(pad + r, end - r, r, Math.PI / 2, Math.PI);
        cr.lineTo(pad, end - arm);
        cr.stroke();
    }

    _drawMorphingRing(cr, rgb, morph, lineWidth) {
        cr.setSourceRGBA(rgb[0], rgb[1], rgb[2], 1.0);
        cr.setLineWidth(lineWidth);

        const pad = 11;
        const end = 64 - pad;
        const half = (end - pad) / 2; // 21
        const r = lerp(7.5, half, morph);
        const arm = lerp(10.5, half, morph);

        // Top-left quadrant
        cr.newPath();
        cr.moveTo(pad, pad + arm);
        if (arm > r)
            cr.lineTo(pad, pad + r);
        cr.arc(pad + r, pad + r, r, Math.PI, Math.PI * 1.5);
        if (arm > r)
            cr.lineTo(pad + arm, pad);
        cr.stroke();

        // Top-right quadrant
        cr.newPath();
        cr.moveTo(end - arm, pad);
        if (arm > r)
            cr.lineTo(end - r, pad);
        cr.arc(end - r, pad + r, r, -Math.PI / 2, 0);
        if (arm > r)
            cr.lineTo(end, pad + arm);
        cr.stroke();

        // Bottom-right quadrant
        cr.newPath();
        cr.moveTo(end, end - arm);
        if (arm > r)
            cr.lineTo(end, end - r);
        cr.arc(end - r, end - r, r, 0, Math.PI / 2);
        if (arm > r)
            cr.lineTo(end - arm, end);
        cr.stroke();

        // Bottom-left quadrant
        cr.newPath();
        cr.moveTo(pad + arm, end);
        if (arm > r)
            cr.lineTo(pad + r, end);
        cr.arc(pad + r, end - r, r, Math.PI / 2, Math.PI);
        if (arm > r)
            cr.lineTo(pad, end - arm);
        cr.stroke();
    }

    _drawFaceFeatures(cr, rgb, alpha, eyeScaleY, smileMood) {
        cr.setSourceRGBA(rgb[0], rgb[1], rgb[2], alpha);
        cr.setLineWidth(3.8);

        // Eyes (vertical Face ID pills with optional blink scale)
        const eyeHalfH = 2.6 * eyeScaleY;
        const eyeY = 26.5;
        cr.newPath();
        cr.moveTo(23.5, eyeY - eyeHalfH);
        cr.lineTo(23.5, eyeY + eyeHalfH);
        cr.stroke();

        cr.newPath();
        cr.moveTo(40.5, eyeY - eyeHalfH);
        cr.lineTo(40.5, eyeY + eyeHalfH);
        cr.stroke();

        // Minimalist nose L-curve
        cr.newPath();
        cr.moveTo(32, 24.5);
        cr.lineTo(32, 33.0);
        cr.curveTo(32, 34.8, 31.0, 35.4, 29.2, 35.4);
        cr.stroke();

        // Mouth (smileMood: +1 friendly smile, 0 flat, -0.35 slight frown)
        const mouthY = 41.5;
        const curveDelta = 6.2 * smileMood;
        cr.newPath();
        cr.moveTo(24.0, mouthY);
        cr.curveTo(28.0, mouthY + curveDelta, 36.0, mouthY + curveDelta, 40.0, mouthY);
        cr.stroke();
    }

    _drawCheckmark(cr, rgb, progress, lineWidth) {
        cr.setSourceRGBA(rgb[0], rgb[1], rgb[2], 1.0);
        cr.setLineWidth(lineWidth);

        // Two-segment checkmark: P0(21.5, 33.0) -> P1(28.8, 40.2) -> P2(43.5, 24.2)
        const x0 = 21.5, y0 = 33.0;
        const x1 = 28.8, y1 = 40.2;
        const x2 = 43.5, y2 = 24.2;

        const split = 0.36;
        cr.newPath();
        cr.moveTo(x0, y0);
        if (progress <= split) {
            const t = progress / split;
            cr.lineTo(lerp(x0, x1, t), lerp(y0, y1, t));
        } else {
            const t = (progress - split) / (1 - split);
            cr.lineTo(x1, y1);
            cr.lineTo(lerp(x1, x2, t), lerp(y1, y2, t));
        }
        cr.stroke();
    }
}
