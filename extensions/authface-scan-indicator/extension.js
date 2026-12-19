import { Extension } from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Dialog from 'resource:///org/gnome/shell/ui/dialog.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as ModalDialog from 'resource:///org/gnome/shell/ui/modalDialog.js';
import AccountsService from 'gi://AccountsService';
import Cairo from 'gi://cairo';
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import Pango from 'gi://Pango';
import St from 'gi://St';

const STATUS_FILENAME = 'face-auth-status';
const CANCEL_FILENAME = 'face-auth-cancel';
const EXT_MARKER_FILENAME = 'face-auth-gnome-ext';

const RESULT_SHOW_MS = 1900;
const SUDO_OK_CLOSE_MS = 780;
const SUDO_FAIL_CLOSE_MS = 920;
const POLKIT_FAIL_RESTORE_MS = 680;
const STALE_SCAN_MS = 10000;
const FRAME_INTERVAL_MS = 16; // ~60 FPS while active
const RETRY_SHAKE_MS = 520;
const FAIL_SHAKE_MS = 540;
const OK_MORPH_MS = 520;

const LOCK_GLYPH_SIZE = 44;
const DIALOG_GLYPH_SIZE = 96; // Matches GNOME Polkit DIALOG_ICON_SIZE

// GNOME session modes where the lock/unlock UI is active.
const LOCKED_MODES = ['unlock-dialog', 'lock-screen'];

const TRANSLATIONS = {
    en: {
        scanning: 'Looking for face…',
        retry: 'Face not recognized, try again…',
        ok: 'Face recognized',
        fail: 'Face not recognized',
        authTitle: 'Authentication Required',
        sudoDescGeneric: 'Authentication is needed to run a command as the super user',
        sudoDescCmd: 'Authentication is needed to run “%s” as the super user',
        usePassword: 'Use Password',
    },
    es: {
        scanning: 'Mire la cámara para autenticar…',
        retry: 'Rostro no reconocido, reintente…',
        ok: 'Rostro reconocido',
        fail: 'Rostro no reconocido',
        authTitle: 'Se necesita autenticación',
        sudoDescGeneric: 'Se necesita autenticación para ejecutar un comando como superusuario',
        sudoDescCmd: 'Se necesita autenticación para ejecutar «%s» como superusuario',
        usePassword: 'Usar contraseña',
    },
    pt: {
        scanning: 'Olhe para a câmera para autenticar…',
        retry: 'Rosto não reconhecido, tente novamente…',
        ok: 'Rosto reconhecido',
        fail: 'Rosto não reconhecido',
        authTitle: 'Autenticação necessária',
        sudoDescGeneric: 'É necessária autenticação para executar um comando como superusuário',
        sudoDescCmd: 'É necessária autenticação para executar “%s” como superusuário',
        usePassword: 'Usar senha',
    },
    zh: {
        scanning: '请看向摄像头以验证…',
        retry: '未识别到人脸，请重试…',
        ok: '人脸已识别',
        fail: '未识别到人脸',
        authTitle: '需要身份验证',
        sudoDescGeneric: '需要身份验证才能以超级用户身份运行命令',
        sudoDescCmd: '需要身份验证才能以超级用户身份运行“%s”',
        usePassword: '使用密码',
    },
    ru: {
        scanning: 'Посмотрите на камеру…',
        retry: 'Лицо не распознано, повторите…',
        ok: 'Лицо распознано',
        fail: 'Лицо не распознано',
        authTitle: 'Требуется аутентификация',
        sudoDescGeneric: 'Для выполнения команды от имени суперпользователя требуется аутентификация',
        sudoDescCmd: 'Для выполнения «%s» от имени суперпользователя требуется аутентификация',
        usePassword: 'Использовать пароль',
    },
    fr: {
        scanning: 'Regardez la caméra…',
        retry: 'Visage non reconnu, réessayez…',
        ok: 'Visage reconnu',
        fail: 'Visage non reconnu',
        authTitle: 'Authentification requise',
        sudoDescGeneric: 'Une authentification est requise pour exécuter une commande en tant que superutilisateur',
        sudoDescCmd: 'Une authentification est requise pour exécuter « %s » en tant que superutilisateur',
        usePassword: 'Utiliser le mot de passe',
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

function animationsEnabled() {
    try {
        return St.Settings.get().enable_animations;
    } catch (_e) {
        return true;
    }
}

function verticalBoxProps(extra = {}) {
    if (Clutter.Orientation && Clutter.Orientation.VERTICAL !== undefined)
        return { orientation: Clutter.Orientation.VERTICAL, ...extra };
    return { vertical: true, ...extra };
}

function parseStatusPayload(text) {
    const lines = text.split('\n');
    const raw = (lines[0] || '').trim();
    if (!raw)
        return null;

    let service = '';
    let command = '';
    for (let i = 1; i < lines.length; i++) {
        const line = lines[i].trim();
        if (line.startsWith('service='))
            service = line.slice('service='.length).trim().toLowerCase();
        else if (line.startsWith('command='))
            command = line.slice('command='.length).trim();
    }

    let kind = null;
    if (raw === 'scanning')
        kind = 'scanning';
    else if (raw === 'retry' || raw.startsWith('retry:'))
        kind = 'retry';
    else if (raw === 'ok')
        kind = 'ok';
    else if (raw === 'fail')
        kind = 'fail';
    else if (raw === 'cancelled')
        kind = 'cancelled';

    if (!kind)
        return null;

    return { raw, kind, service, command };
}

// GNOME HIG palette colors (0..1 RGB)
const COLOR_BLUE = [0.384, 0.627, 0.918];    // Blue 2  #62a0ea
const COLOR_BLUE_LT = [0.600, 0.757, 0.945]; // Blue 1  #99c1f1
const COLOR_GREEN = [0.341, 0.890, 0.537];   // Green 2 #57e389
const COLOR_RED = [0.965, 0.380, 0.318];     // Red 1   #f66151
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

/**
 * Reusable 60 FPS Apple Face ID-inspired Cairo vector glyph.
 * Used at 44x44 in the lock-screen pill and at 96x96 (with a circular
 * emblem backdrop matching GNOME's UserWidget.Avatar) in Polkit and sudo dialogs.
 */
class FaceIdGlyph {
    constructor(size, { circularBadge = false } = {}) {
        this._size = size;
        this._circularBadge = circularBadge;
        this._state = 'idle';
        this._stateStartUs = 0;
        this._scanOriginUs = 0;
        this._animTimeoutId = null;
        this._onRetrySettled = null;

        this.actor = new St.DrawingArea({
            width: size,
            height: size,
            reactive: false,
            x_align: Clutter.ActorAlign.CENTER,
            y_align: Clutter.ActorAlign.CENTER,
        });
        this._repaintId = this.actor.connect('repaint', area => this._draw(area));
    }

    setState(state, onRetrySettled = null) {
        const now = GLib.get_monotonic_time();
        this._state = state;
        this._stateStartUs = now;
        this._onRetrySettled = onRetrySettled;

        if (state === 'scanning') {
            this._scanOriginUs = now;
        } else if (state === 'retry' && this._scanOriginUs === 0) {
            this._scanOriginUs = now;
        } else if (state === 'idle') {
            this.stop();
            this.actor?.queue_repaint();
            return;
        }

        if (animationsEnabled())
            this._startLoop();
        else
            this.stop();

        this.actor?.queue_repaint();
    }

    stop() {
        if (this._animTimeoutId !== null) {
            GLib.source_remove(this._animTimeoutId);
            this._animTimeoutId = null;
        }
    }

    destroy() {
        this.stop();
        if (this.actor) {
            if (this._repaintId) {
                this.actor.disconnect(this._repaintId);
                this._repaintId = null;
            }
            this.actor.destroy();
            this.actor = null;
        }
        this._state = 'idle';
        this._onRetrySettled = null;
    }

    _startLoop() {
        if (this._animTimeoutId !== null)
            return;

        this._animTimeoutId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, FRAME_INTERVAL_MS, () => {
            if (!this.actor || !this.actor.visible) {
                this._animTimeoutId = null;
                return GLib.SOURCE_REMOVE;
            }

            const elapsedMs = (GLib.get_monotonic_time() - this._stateStartUs) / 1000;

            if (this._state === 'retry' && elapsedMs >= RETRY_SHAKE_MS) {
                this._state = 'scanning';
                this._stateStartUs = GLib.get_monotonic_time();
                if (this._onRetrySettled) {
                    const cb = this._onRetrySettled;
                    this._onRetrySettled = null;
                    cb();
                }
            }

            this.actor.queue_repaint();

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

    _draw(area) {
        const cr = area.get_context();
        const [surfaceW, surfaceH] = area.get_surface_size();
        const size = Math.min(surfaceW, surfaceH);

        try {
            cr.setOperator(Cairo.Operator.CLEAR);
            cr.paint();
            cr.setOperator(Cairo.Operator.OVER);

            if (size <= 0 || this._state === 'idle')
                return;

            cr.translate((surfaceW - size) / 2, (surfaceH - size) / 2);

            const animated = animationsEnabled();
            const now = GLib.get_monotonic_time();
            const stateSec = animated ? (now - this._stateStartUs) / 1_000_000 : 10.0;
            const scanSec = animated ? (now - this._scanOriginUs) / 1_000_000 : 0.0;

            if (this._circularBadge) {
                // Draw subtle dark-glass circular badge matching GNOME's 96px avatar silhouette,
                // then render the Face ID vector inside a comfortable inner inset.
                const cx = size / 2;
                const cy = size / 2;
                const radius = size / 2 - 2;

                let tint = COLOR_BLUE;
                let ringAlpha = 0.34;
                if (this._state === 'ok') {
                    const mp = animated ? easeOutCubic(clamp(stateSec / (OK_MORPH_MS / 1000), 0, 1)) : 1;
                    tint = lerpColor(COLOR_BLUE, COLOR_GREEN, mp);
                    ringAlpha = 0.48;
                } else if (this._state === 'retry' || this._state === 'fail') {
                    tint = COLOR_RED;
                    ringAlpha = 0.50;
                }

                // Soft tinted disc fill
                cr.setSourceRGBA(tint[0], tint[1], tint[2], 0.11);
                cr.arc(cx, cy, radius, 0, Math.PI * 2);
                cr.fill();

                // Hairline circular border
                cr.setSourceRGBA(tint[0], tint[1], tint[2], ringAlpha);
                cr.setLineWidth(1.5);
                cr.arc(cx, cy, radius, 0, Math.PI * 2);
                cr.stroke();

                const inset = size * 0.14;
                const inner = size - inset * 2;
                cr.translate(inset, inset);
                cr.scale(inner / 64, inner / 64);
            } else {
                cr.scale(size / 64, size / 64);
            }

            cr.setLineCap(Cairo.LineCap.ROUND);
            cr.setLineJoin(Cairo.LineJoin.ROUND);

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
                const bp = (cycle - 2.22) / 0.18;
                eyeScaleY = Math.max(0.14, Math.abs(Math.cos(bp * Math.PI)));
            }
        }

        // Translucent sweeping IR scan bar clipped inside the rounded frame.
        if (animated) {
            cr.save();
            this._roundedRectPath(cr, 12, 12, 40, 40, 10);
            cr.clip();

            const sweepPhase = (Math.sin(t * 2.6 - Math.PI / 2) + 1) / 2;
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
        const osc = isFinalFail ? 5.0 : 4.0;
        const decay = Math.pow(1 - p, 1.15);
        const frameShake = Math.sin(p * Math.PI * osc) * decay * (isFinalFail ? 4.8 : 3.6);
        const faceShake = Math.sin(p * Math.PI * osc + 0.35) * decay * (isFinalFail ? 7.2 : 5.4);

        const blinkPulse = 0.5 + 0.5 * Math.sin(p * Math.PI * 4);
        const redColor = lerpColor(COLOR_RED, COLOR_RED_BRT, blinkPulse * (1 - p));
        const frameColor = isFinalFail
            ? redColor
            : lerpColor(redColor, COLOR_BLUE, easeOutCubic(p));
        const faceColor = isFinalFail
            ? lerpColor(COLOR_RED_BRT, COLOR_WHITE, easeOutCubic(p) * 0.25)
            : lerpColor(redColor, COLOR_WHITE, easeOutCubic(p));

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

        const pop = p < 0.5
            ? lerp(1.0, 1.08, easeOutCubic(p / 0.5))
            : lerp(1.08, 1.0, easeOutCubic((p - 0.5) / 0.5));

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

        if (morph < 0.98) {
            this._drawMorphingRing(cr, color, morph, 4.0);
        } else {
            cr.setSourceRGBA(color[0], color[1], color[2], 1.0);
            cr.setLineWidth(4.0);
            cr.arc(32, 32, 21, 0, Math.PI * 2);
            cr.stroke();
        }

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
        const end = 64 - pad;
        const arm = 10.5;
        const r = 7.5;

        cr.newPath();
        cr.moveTo(pad, pad + arm);
        cr.lineTo(pad, pad + r);
        cr.arc(pad + r, pad + r, r, Math.PI, Math.PI * 1.5);
        cr.lineTo(pad + arm, pad);
        cr.stroke();

        cr.newPath();
        cr.moveTo(end - arm, pad);
        cr.lineTo(end - r, pad);
        cr.arc(end - r, pad + r, r, -Math.PI / 2, 0);
        cr.lineTo(end, pad + arm);
        cr.stroke();

        cr.newPath();
        cr.moveTo(end, end - arm);
        cr.lineTo(end, end - r);
        cr.arc(end - r, end - r, r, 0, Math.PI / 2);
        cr.lineTo(end - arm, end);
        cr.stroke();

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
        const half = (end - pad) / 2;
        const r = lerp(7.5, half, morph);
        const arm = lerp(10.5, half, morph);

        cr.newPath();
        cr.moveTo(pad, pad + arm);
        if (arm > r)
            cr.lineTo(pad, pad + r);
        cr.arc(pad + r, pad + r, r, Math.PI, Math.PI * 1.5);
        if (arm > r)
            cr.lineTo(pad + arm, pad);
        cr.stroke();

        cr.newPath();
        cr.moveTo(end - arm, pad);
        if (arm > r)
            cr.lineTo(end - r, pad);
        cr.arc(end - r, pad + r, r, -Math.PI / 2, 0);
        if (arm > r)
            cr.lineTo(end, pad + arm);
        cr.stroke();

        cr.newPath();
        cr.moveTo(end, end - arm);
        if (arm > r)
            cr.lineTo(end, end - r);
        cr.arc(end - r, end - r, r, 0, Math.PI / 2);
        if (arm > r)
            cr.lineTo(end - arm, end);
        cr.stroke();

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

        cr.newPath();
        cr.moveTo(32, 24.5);
        cr.lineTo(32, 33.0);
        cr.curveTo(32, 34.8, 31.0, 35.4, 29.2, 35.4);
        cr.stroke();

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

/**
 * Native GNOME ModalDialog styled identically to Polkit's AuthenticationDialog,
 * shown when `sudo` is invoked from a graphical GNOME terminal.
 */
const SudoFaceDialog = GObject.registerClass(
class SudoFaceDialog extends ModalDialog.ModalDialog {
    _init(strings, command, onUsePassword) {
        super._init({ styleClass: 'prompt-dialog' });

        this._strings = strings;
        this._onUsePassword = onUsePassword;
        this._dismissedByUser = false;

        const description = command
            ? strings.sudoDescCmd.replace('%s', command)
            : strings.sudoDescGeneric;

        const headerContent = new Dialog.MessageDialogContent({
            title: strings.authTitle,
            description,
        });
        this.contentLayout.add_child(headerContent);

        const bodyContent = new Dialog.MessageDialogContent();

        const userBox = new St.BoxLayout(verticalBoxProps({
            style_class: 'polkit-dialog-user-layout',
        }));
        bodyContent.add_child(userBox);

        this._glyph = new FaceIdGlyph(DIALOG_GLYPH_SIZE, { circularBadge: true });
        userBox.add_child(this._glyph.actor);

        const userName = GLib.get_user_name();
        this._user = AccountsService.UserManager.get_default().get_user(userName);

        this._userLabel = new St.Label({
            style_class: 'polkit-dialog-user-label',
            text: this._resolveDisplayName(userName),
            x_align: Clutter.ActorAlign.CENTER,
        });
        userBox.add_child(this._userLabel);

        this._userChangedId = this._user.connect('notify::is-loaded', () => {
            if (this._userLabel)
                this._userLabel.set_text(this._resolveDisplayName(userName));
        });

        this._statusLabel = new St.Label({
            style_class: 'prompt-dialog-info-label',
            text: strings.scanning,
            x_align: Clutter.ActorAlign.CENTER,
        });
        this._statusLabel.clutter_text.ellipsize = Pango.EllipsizeMode.NONE;
        this._statusLabel.clutter_text.line_wrap = true;
        bodyContent.add_child(this._statusLabel);

        this.contentLayout.add_child(bodyContent);

        this._usePasswordButton = this.addButton({
            label: strings.usePassword,
            action: () => {
                this._dismissedByUser = true;
                if (this._onUsePassword)
                    this._onUsePassword();
                this.close();
            },
            key: Clutter.KEY_Escape,
        });
    }

    _resolveDisplayName(fallback) {
        if (this._user && this._user.is_loaded) {
            const real = this._user.get_real_name();
            if (real && real.trim().length > 0)
                return real;
        }
        return fallback;
    }

    setScanState(kind) {
        if (!this._glyph || !this._statusLabel)
            return;

        if (kind === 'scanning') {
            this._statusLabel.style_class = 'prompt-dialog-info-label';
            this._statusLabel.set_text(this._strings.scanning);
            this._glyph.setState('scanning');
        } else if (kind === 'retry') {
            this._statusLabel.style_class = 'prompt-dialog-error-label';
            this._statusLabel.set_text(this._strings.retry);
            this._glyph.setState('retry', () => {
                if (this._statusLabel) {
                    this._statusLabel.style_class = 'prompt-dialog-info-label';
                    this._statusLabel.set_text(this._strings.scanning);
                }
            });
        } else if (kind === 'ok') {
            this._statusLabel.style_class = 'prompt-dialog-info-label';
            this._statusLabel.set_text(this._strings.ok);
            if (this._usePasswordButton)
                this._usePasswordButton.reactive = false;
            this._glyph.setState('ok');
        } else if (kind === 'fail') {
            this._statusLabel.style_class = 'prompt-dialog-error-label';
            this._statusLabel.set_text(this._strings.fail);
            this._glyph.setState('fail');
        }
    }

    cleanup() {
        if (this._user && this._userChangedId) {
            this._user.disconnect(this._userChangedId);
            this._userChangedId = 0;
        }
        this._user = null;
        if (this._glyph) {
            this._glyph.destroy();
            this._glyph = null;
        }
        this._userLabel = null;
        this._statusLabel = null;
        this._usePasswordButton = null;
        this._onUsePassword = null;
    }
});

export default class AuthFaceScanIndicator extends Extension {
    enable() {
        this._strings = detectStrings();
        this._monitor = null;
        this._monitorChangedId = null;
        this._hideTimeoutId = null;
        this._staleTimeoutId = null;
        this._lastEventKey = null;

        // Polkit native dialog integration state
        this._polkitDialog = null;
        this._polkitGlyph = null;
        this._polkitClosedId = 0;
        this._polkitRetryTimeoutId = null;
        this._polkitRestoreTimeoutId = null;

        // Sudo native modal dialog state
        this._sudoDialog = null;
        this._sudoCloseTimeoutId = null;
        this._sudoClosedId = 0;

        // Lock-screen pill actors
        this._lockGlyph = new FaceIdGlyph(LOCK_GLYPH_SIZE, { circularBadge: false });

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
        this._box.add_child(this._lockGlyph.actor);
        this._box.add_child(this._label);

        this._actor = new St.Bin({
            reactive: false,
            visible: false,
            style: pillStyle('rgba(255, 255, 255, 0.16)'),
        });
        this._actor.set_pivot_point(0.5, 0.5);
        this._actor.set_child(this._box);

        Main.uiGroup.add_child(this._actor);

        this._notifyId = this._actor.connect('notify::size', () => this._place());
        this._monitorsId = Main.layoutManager.connect('monitors-changed', () => this._place());
        this._modeId = Main.sessionMode.connect('updated', () => this._onModeChanged());

        this._place();
        this._writeExtMarker();
        this._startWatching();
        this._onModeChanged();
    }

    disable() {
        this._stopWatching();
        this._clearHideTimeout();
        this._clearStaleTimeout();
        this._detachPolkitDialog();
        this._closeSudoDialog(true);
        this._removeExtMarker();

        if (this._modeId) {
            Main.sessionMode.disconnect(this._modeId);
            this._modeId = null;
        }
        if (this._monitorsId) {
            Main.layoutManager.disconnect(this._monitorsId);
            this._monitorsId = null;
        }
        if (this._lockGlyph) {
            this._lockGlyph.destroy();
            this._lockGlyph = null;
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
        this._label = null;
        this._box = null;
        this._lastEventKey = null;
    }

    _isLocked() {
        return Main.sessionMode && LOCKED_MODES.includes(Main.sessionMode.currentMode);
    }

    _runtimePath(filename) {
        return GLib.build_filenamev([GLib.get_user_runtime_dir(), filename]);
    }

    _writeExtMarker() {
        try {
            const pid = new Gio.Credentials().get_unix_pid();
            const mode = this._isLocked() ? 'locked' : 'user';
            GLib.file_set_contents(this._runtimePath(EXT_MARKER_FILENAME), `${pid}\n${mode}\n`);
        } catch (e) {
            console.error('authFace: could not write GNOME extension marker:', e);
        }
    }

    _removeExtMarker() {
        try {
            Gio.File.new_for_path(this._runtimePath(EXT_MARKER_FILENAME)).delete(null);
        } catch (_e) {
            /* already gone */
        }
    }

    _writeCancelMarker() {
        try {
            GLib.file_set_contents(this._runtimePath(CANCEL_FILENAME), '1\n');
        } catch (e) {
            console.error('authFace: could not write cancel marker:', e);
        }
    }

    _startWatching() {
        if (this._monitor)
            return;
        try {
            const file = Gio.File.new_for_path(this._runtimePath(STATUS_FILENAME));
            this._monitor = file.monitor_file(Gio.FileMonitorFlags.NONE, null);
            this._monitorChangedId = this._monitor.connect('changed', () => this._onStatusChanged());
        } catch (e) {
            console.error('authFace: could not watch scan status file:', e);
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
            const [ok, contents] = GLib.file_get_contents(this._runtimePath(STATUS_FILENAME));
            if (!ok || contents === null || contents.length === 0)
                return null;
            return parseStatusPayload(new TextDecoder().decode(contents));
        } catch (_e) {
            return null;
        }
    }

    _unlinkStatus() {
        try {
            Gio.File.new_for_path(this._runtimePath(STATUS_FILENAME)).delete(null);
        } catch (_e) {
            /* already gone */
        }
    }

    _onModeChanged() {
        this._writeExtMarker();
        if (this._isLocked()) {
            this._detachPolkitDialog();
            this._closeSudoDialog();
            this._onStatusChanged();
        } else {
            this._hidePillImmediate();
        }
    }

    _onStatusChanged() {
        const parsed = this._readStatus();
        if (parsed === null) {
            if (this._isLocked())
                this._hidePillAnimated();
            return;
        }

        const eventKey = `${parsed.raw}|${parsed.service}|${parsed.command}`;
        if (eventKey === this._lastEventKey)
            return;
        this._lastEventKey = eventKey;

        // 1. Lock screen / unlock dialog -> floating Face ID pill
        if (this._isLocked()) {
            this._handleLockScreenStatus(parsed);
            return;
        }

        // 2. Unlocked desktop -> native Polkit dialog avatar replacement
        if (parsed.service.startsWith('polkit')) {
            this._handlePolkitStatus(parsed);
            return;
        }

        // 3. Unlocked desktop -> native GNOME ModalDialog for `sudo`
        if (parsed.service === 'sudo' || parsed.service === 'sudo-i') {
            this._handleSudoStatus(parsed);
            return;
        }
    }

    // ---- Surface A: Lock Screen Pill ----

    _handleLockScreenStatus(parsed) {
        if (parsed.kind === 'scanning') {
            this._clearHideTimeout();
            this._label.set_text(this._strings.scanning);
            this._actor.set_style(pillStyle('rgba(98, 160, 234, 0.42)'));
            this._presentPill();
            this._lockGlyph.setState('scanning');
            this._armStaleTimeout();
        } else if (parsed.kind === 'retry') {
            this._clearHideTimeout();
            this._label.set_text(this._strings.retry);
            this._actor.set_style(pillStyle('rgba(246, 97, 81, 0.55)'));
            this._presentPill();
            this._lockGlyph.setState('retry', () => {
                if (this._actor)
                    this._actor.set_style(pillStyle('rgba(98, 160, 234, 0.42)'));
            });
            this._armStaleTimeout();
        } else if (parsed.kind === 'ok' || parsed.kind === 'fail') {
            const success = parsed.kind === 'ok';
            this._clearStaleTimeout();
            this._label.set_text(success ? this._strings.ok : this._strings.fail);
            this._actor.set_style(pillStyle(
                success ? 'rgba(87, 227, 137, 0.55)' : 'rgba(246, 97, 81, 0.65)'
            ));
            this._presentPill();
            this._lockGlyph.setState(success ? 'ok' : 'fail');

            this._clearHideTimeout();
            this._hideTimeoutId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, RESULT_SHOW_MS, () => {
                this._hideTimeoutId = null;
                this._hidePillAnimated();
                this._unlinkStatus();
                return GLib.SOURCE_REMOVE;
            });
        } else if (parsed.kind === 'cancelled') {
            this._hidePillAnimated();
            this._unlinkStatus();
        }
    }

    _presentPill() {
        if (!this._actor)
            return;
        const wasVisible = this._actor.visible;
        this._actor.remove_all_transitions();
        this._actor.visible = true;
        this._place();

        if (!wasVisible && animationsEnabled()) {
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

    _hidePillAnimated() {
        this._lockGlyph?.setState('idle');
        this._clearHideTimeout();
        this._clearStaleTimeout();
        this._lastEventKey = null;

        if (!this._actor || !this._actor.visible)
            return;

        if (animationsEnabled()) {
            this._actor.remove_all_transitions();
            this._actor.ease({
                opacity: 0,
                scale_x: 0.92,
                scale_y: 0.92,
                duration: 180,
                mode: Clutter.AnimationMode.EASE_OUT_QUAD,
                onComplete: () => {
                    if (this._actor)
                        this._actor.visible = false;
                },
            });
        } else {
            this._actor.visible = false;
        }
    }

    _hidePillImmediate() {
        this._lockGlyph?.setState('idle');
        this._clearHideTimeout();
        this._clearStaleTimeout();
        this._lastEventKey = null;
        if (this._actor) {
            this._actor.remove_all_transitions();
            this._actor.visible = false;
            this._actor.opacity = 255;
            this._actor.scale_x = 1.0;
            this._actor.scale_y = 1.0;
        }
    }

    // ---- Surface B: Native GNOME Polkit Dialog Avatar Replacement ----

    _findPolkitDialog() {
        return Main.componentManager?._allComponents?.polkitAgent?._currentDialog ?? null;
    }

    _handlePolkitStatus(parsed, retriesLeft = 20) {
        this._clearPolkitRetryTimeout();

        const dialog = this._findPolkitDialog();
        if (!dialog) {
            if ((parsed.kind === 'scanning' || parsed.kind === 'retry') && retriesLeft > 0) {
                this._polkitRetryTimeoutId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 25, () => {
                    this._polkitRetryTimeoutId = null;
                    this._handlePolkitStatus(parsed, retriesLeft - 1);
                    return GLib.SOURCE_REMOVE;
                });
            } else if (parsed.kind === 'ok' || parsed.kind === 'fail' || parsed.kind === 'cancelled') {
                this._detachPolkitDialog();
                this._unlinkStatus();
            }
            return;
        }

        if (parsed.kind === 'cancelled') {
            this._detachPolkitDialog();
            this._unlinkStatus();
            return;
        }

        this._attachPolkitDialog(dialog);

        if (parsed.kind === 'scanning') {
            this._clearPolkitRestoreTimeout();
            this._setPolkitLabels(dialog, this._strings.scanning, false);
            this._polkitGlyph?.setState('scanning');
            if (typeof dialog._ensureOpen === 'function')
                dialog._ensureOpen();
            this._armStaleTimeout();
        } else if (parsed.kind === 'retry') {
            this._clearPolkitRestoreTimeout();
            this._setPolkitLabels(dialog, this._strings.retry, true);
            this._polkitGlyph?.setState('retry', () => {
                if (this._polkitDialog === dialog)
                    this._setPolkitLabels(dialog, this._strings.scanning, false);
            });
            if (typeof dialog._ensureOpen === 'function')
                dialog._ensureOpen();
            this._armStaleTimeout();
        } else if (parsed.kind === 'ok') {
            this._clearStaleTimeout();
            this._clearPolkitRestoreTimeout();
            this._setPolkitLabels(dialog, this._strings.ok, false);
            this._polkitGlyph?.setState('ok');
            this._unlinkStatus();
        } else if (parsed.kind === 'fail') {
            this._clearStaleTimeout();
            this._setPolkitLabels(dialog, this._strings.fail, true);
            this._polkitGlyph?.setState('fail');
            this._unlinkStatus();

            // After the red head-shake plays, restore the user's profile avatar cleanly
            // while GNOME's password entry is shown for password fallback.
            this._clearPolkitRestoreTimeout();
            this._polkitRestoreTimeoutId = GLib.timeout_add(
                GLib.PRIORITY_DEFAULT,
                POLKIT_FAIL_RESTORE_MS,
                () => {
                    this._polkitRestoreTimeoutId = null;
                    this._detachPolkitDialog();
                    return GLib.SOURCE_REMOVE;
                }
            );
        }
    }

    _attachPolkitDialog(dialog) {
        if (this._polkitDialog === dialog && this._polkitGlyph)
            return;

        this._detachPolkitDialog();

        const avatar = dialog._userAvatar;
        const parent = avatar?.get_parent();
        if (!avatar || !parent)
            return;

        this._polkitDialog = dialog;
        this._polkitGlyph = new FaceIdGlyph(DIALOG_GLYPH_SIZE, { circularBadge: true });

        avatar.visible = false;
        parent.insert_child_above(this._polkitGlyph.actor, avatar);

        this._polkitClosedId = dialog.connect('closed', () => {
            if (this._polkitGlyph && (this._polkitGlyph._state === 'scanning' || this._polkitGlyph._state === 'retry'))
                this._writeCancelMarker();
            this._detachPolkitDialog();
            this._unlinkStatus();
        });
    }

    _setPolkitLabels(dialog, text, isError) {
        try {
            if (isError) {
                if (dialog._errorMessageLabel) {
                    dialog._errorMessageLabel.set_text(text);
                    dialog._errorMessageLabel.show();
                }
                dialog._infoMessageLabel?.hide();
                dialog._nullMessageLabel?.hide();
            } else {
                if (dialog._infoMessageLabel) {
                    dialog._infoMessageLabel.set_text(text);
                    dialog._infoMessageLabel.show();
                }
                dialog._errorMessageLabel?.hide();
                dialog._nullMessageLabel?.hide();
            }
        } catch (_e) {
            /* dialog already closing */
        }
    }

    _detachPolkitDialog() {
        this._clearPolkitRetryTimeout();
        this._clearPolkitRestoreTimeout();

        const dialog = this._polkitDialog;
        if (dialog) {
            if (this._polkitClosedId) {
                try {
                    dialog.disconnect(this._polkitClosedId);
                } catch (_e) {
                    /* ignore */
                }
                this._polkitClosedId = 0;
            }
            if (dialog._userAvatar) {
                try {
                    dialog._userAvatar.visible = true;
                } catch (_e) {
                    /* ignore */
                }
            }
        }

        if (this._polkitGlyph) {
            const parent = this._polkitGlyph.actor?.get_parent();
            if (parent)
                parent.remove_child(this._polkitGlyph.actor);
            this._polkitGlyph.destroy();
            this._polkitGlyph = null;
        }

        this._polkitDialog = null;
    }

    _clearPolkitRetryTimeout() {
        if (this._polkitRetryTimeoutId !== null) {
            GLib.source_remove(this._polkitRetryTimeoutId);
            this._polkitRetryTimeoutId = null;
        }
    }

    _clearPolkitRestoreTimeout() {
        if (this._polkitRestoreTimeoutId !== null) {
            GLib.source_remove(this._polkitRestoreTimeoutId);
            this._polkitRestoreTimeoutId = null;
        }
    }

    // ---- Surface C: Native GNOME ModalDialog for `sudo` ----

    _handleSudoStatus(parsed) {
        if (parsed.kind === 'cancelled') {
            this._closeSudoDialog();
            this._unlinkStatus();
            return;
        }

        if (parsed.kind === 'scanning') {
            this._clearSudoCloseTimeout();
            this._ensureSudoDialog(parsed.command);
            this._sudoDialog?.setScanState('scanning');
            this._armStaleTimeout();
        } else if (parsed.kind === 'retry') {
            this._clearSudoCloseTimeout();
            this._ensureSudoDialog(parsed.command);
            this._sudoDialog?.setScanState('retry');
            this._armStaleTimeout();
        } else if (parsed.kind === 'ok' || parsed.kind === 'fail') {
            this._clearStaleTimeout();
            const success = parsed.kind === 'ok';
            if (!this._sudoDialog)
                this._ensureSudoDialog(parsed.command);
            this._sudoDialog?.setScanState(success ? 'ok' : 'fail');
            this._unlinkStatus();

            this._clearSudoCloseTimeout();
            this._sudoCloseTimeoutId = GLib.timeout_add(
                GLib.PRIORITY_DEFAULT,
                success ? SUDO_OK_CLOSE_MS : SUDO_FAIL_CLOSE_MS,
                () => {
                    this._sudoCloseTimeoutId = null;
                    this._closeSudoDialog();
                    return GLib.SOURCE_REMOVE;
                }
            );
        }
    }

    _ensureSudoDialog(command) {
        if (this._sudoDialog)
            return;

        const dialog = new SudoFaceDialog(
            this._strings,
            command,
            () => this._writeCancelMarker()
        );
        this._sudoDialog = dialog;
        this._sudoClosedId = dialog.connect('closed', () => {
            this._clearSudoCloseTimeout();
            this._clearStaleTimeout();
            if (this._sudoDialog === dialog) {
                if (this._sudoClosedId) {
                    dialog.disconnect(this._sudoClosedId);
                    this._sudoClosedId = 0;
                }
                dialog.cleanup();
                this._sudoDialog = null;
                this._lastEventKey = null;
            }
        });

        if (!dialog.open()) {
            this._closeSudoDialog(true);
        }
    }

    _closeSudoDialog(immediate = false) {
        this._clearSudoCloseTimeout();
        const dialog = this._sudoDialog;
        if (!dialog)
            return;

        if (immediate) {
            if (this._sudoClosedId) {
                try {
                    dialog.disconnect(this._sudoClosedId);
                } catch (_e) {
                    /* ignore */
                }
                this._sudoClosedId = 0;
            }
            this._sudoDialog = null;
            this._lastEventKey = null;
            dialog.cleanup();
            try {
                dialog.close();
            } catch (_e) {
                /* already closed */
            }
            return;
        }

        // Stop 60fps repainting while keeping the final glyph frame visible during
        // GNOME's smooth fade-out transition; the 'closed' signal runs cleanup().
        dialog._glyph?.stop();
        try {
            dialog.close();
        } catch (_e) {
            this._closeSudoDialog(true);
        }
    }

    _clearSudoCloseTimeout() {
        if (this._sudoCloseTimeoutId !== null) {
            GLib.source_remove(this._sudoCloseTimeoutId);
            this._sudoCloseTimeoutId = null;
        }
    }

    // ---- Shared Timers & Positioning ----

    _armStaleTimeout() {
        this._clearStaleTimeout();
        this._staleTimeoutId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, STALE_SCAN_MS, () => {
            this._staleTimeoutId = null;
            const cur = this._readStatus();
            if (cur && (cur.kind === 'scanning' || cur.kind === 'retry')) {
                this._unlinkStatus();
                this._hidePillAnimated();
                this._detachPolkitDialog();
                this._closeSudoDialog();
            }
            return GLib.SOURCE_REMOVE;
        });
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
}
