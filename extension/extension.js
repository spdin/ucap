import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import Pango from 'gi://Pango';
import St from 'gi://St';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';

import {Dictation} from './dictation.js';

// install.sh puts the helper and the models in the user's data folder, the Debian package in a system one
const HOME = [GLib.get_user_data_dir(), ...GLib.get_system_data_dirs()]
    .map(dir => GLib.build_filenamev([dir, 'ucap']))
    .find(dir => GLib.file_test(`${dir}/bin/ucap-helper`, GLib.FileTest.IS_EXECUTABLE)) ?? '/usr/lib/ucap';
const BARS = 48;

const STATUS = {
    idle: 'Done',
    loading: 'Getting ready…',
    recording: 'Listening',
    finishing: 'Finishing the text…',
    error: 'Something went wrong',
};

const Indicator = GObject.registerClass(
class UcapIndicator extends PanelMenu.Button {
    _init(settings) {
        super._init(0.5, 'Ucap');
        this._settings = settings;
        this._levels = new Array(BARS).fill(0);
        this._copied = false;
        this._dictation = new Dictation({
            command: lang => [`${HOME}/bin/ucap-helper`, '--lang', lang, '--models', `${HOME}/models`],
            onChange: () => this._sync(),
            onLevel: v => this._addLevel(v),
        });

        this._icon = new St.Icon({icon_name: 'audio-input-microphone-symbolic', style_class: 'system-status-icon'});
        this.add_child(this._icon);
        this._buildPanel();
        this._sync();

        this.menu.connect('open-state-changed', (_menu, open) => {
            if (open)
                this._start();
            else
                this._dictation.discard();
            this._sync();
        });
    }

    _buildPanel() {
        const section = new PopupMenu.PopupMenuSection();
        this.menu.addMenuItem(section);
        const box = new St.BoxLayout({vertical: true, x_expand: true, style_class: 'ucap-box'});
        section.actor.add_child(box);

        const header = new St.BoxLayout({style_class: 'ucap-row'});
        this._status = new St.Label({x_expand: true, y_align: Clutter.ActorAlign.CENTER, style_class: 'ucap-status'});
        header.add_child(this._status);
        this._languages = ['id', 'en'].map(lang => {
            const button = new St.Button({label: lang.toUpperCase(), can_focus: true, style_class: 'button ucap-language'});
            button.connect('clicked', () => this._setLanguage(lang));
            header.add_child(button);
            return {lang, button};
        });
        box.add_child(header);

        this._wave = new St.DrawingArea({style_class: 'ucap-wave', x_expand: true});
        this._wave.connect('repaint', area => this._drawWave(area));
        box.add_child(this._wave);

        this._text = new St.Label({x_expand: true, style_class: 'ucap-text'});
        this._text.clutter_text.set({line_wrap: true, line_wrap_mode: Pango.WrapMode.WORD_CHAR, ellipsize: Pango.EllipsizeMode.NONE});
        const inner = new St.BoxLayout({vertical: true, x_expand: true});
        inner.add_child(this._text);
        this._scroll = new St.ScrollView({
            style_class: 'ucap-scroll', x_expand: true, child: inner,
            hscrollbar_policy: St.PolicyType.NEVER, vscrollbar_policy: St.PolicyType.AUTOMATIC,
        });
        // keep the newest words in view
        const adjustment = this._scroll.vadjustment;
        adjustment.connect('changed', () => (adjustment.value = adjustment.upper - adjustment.page_size));
        box.add_child(this._scroll);

        const footer = new St.BoxLayout({style_class: 'ucap-row'});
        this._toggle = new St.Button({can_focus: true, x_expand: true, style_class: 'button'});
        this._toggle.connect('clicked', () => this._active ? this._dictation.stop() : this._start());
        this._copy = new St.Button({can_focus: true, x_expand: true, style_class: 'button default'});
        this._copy.connect('clicked', () => this._copyText());
        footer.add_child(this._toggle);
        footer.add_child(this._copy);
        box.add_child(footer);
    }

    get _active() {
        return ['loading', 'recording', 'finishing'].includes(this._dictation.state);
    }

    _start() {
        this._copied = false;
        this._levels.fill(0);
        this._dictation.start(this._settings.get_string('language'));
    }

    async _setLanguage(lang) {
        if (lang === this._settings.get_string('language'))
            return;
        this._settings.set_string('language', lang);
        this._sync();
        if (this._active && await this._dictation.stop() !== null)
            this._start();
    }

    async _copyText() {
        const text = await this._dictation.stop();
        if (!text)
            return;
        St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, text);
        this._copied = true;
        this._sync();
    }

    _addLevel(v) {
        this._levels.shift();
        this._levels.push(v);
        this._wave.queue_repaint();
    }

    _sync() {
        const {state, text, reason, message} = this._dictation;
        const active = this._active;
        this._icon[this.menu.isOpen && active ? 'add_style_class_name' : 'remove_style_class_name']('ucap-recording');
        this._status.text = state === 'idle' && reason === 'silence' ? 'Stopped after 15 seconds of silence' : STATUS[state];
        this._text.text = [text, message].filter(s => s).join('\n\n') || (active ? 'Start talking…' : 'No speech was recognized.');
        this._text[text || message ? 'remove_style_class_name' : 'add_style_class_name']('ucap-hint');
        this._toggle.label = active ? 'Stop' : 'Continue';
        this._toggle.reactive = state !== 'finishing';
        this._copy.label = this._copied ? 'Copied ✓' : 'Copy';
        this._copy.reactive = Boolean(text) && state !== 'finishing';
        this._copy.opacity = text ? 255 : 128;
        const current = this._settings.get_string('language');
        this._languages.forEach(({lang, button}) => (button.checked = lang === current));
        if (!active) {
            this._levels.fill(0);
            this._wave.queue_repaint();
        }
    }

    _drawWave(area) {
        const cr = area.get_context();
        const [width, height] = area.get_surface_size();
        const color = area.get_theme_node().get_foreground_color();
        const step = width / BARS;
        cr.setSourceRGBA(color.red / 255, color.green / 255, color.blue / 255, 1);
        this._levels.forEach((v, i) => {
            const h = Math.max(2, v * height);
            cr.rectangle(i * step + step * 0.2, (height - h) / 2, step * 0.6, h);
        });
        cr.fill();
        cr.$dispose();
    }

    destroy() {
        this._dictation.discard();
        super.destroy();
    }
});

export default class UcapExtension extends Extension {
    enable() {
        this._indicator = new Indicator(this.getSettings());
        Main.panel.addToStatusArea(this.uuid, this._indicator);
    }

    disable() {
        this._indicator?.destroy();
        this._indicator = null;
    }
}
