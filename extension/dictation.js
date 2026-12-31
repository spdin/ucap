// Runs ucap-helper and keeps the dictated text. No UI here, so it can be tested with plain gjs.

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

const join = (...parts) => parts.filter(p => p).join(' ');

export class Dictation {
    /** command(lang) returns the helper's argv. */
    constructor({command, onChange = () => {}, onLevel = () => {}}) {
        this._command = command;
        this._onChange = onChange;
        this._onLevel = onLevel;
        this._run = null;
        this._clear();
    }

    /** idle, loading, recording, finishing or error */
    get state() {
        return this._state;
    }

    get text() {
        return join(this._before, this._final, this._partial);
    }

    get reason() {
        return this._reason;
    }

    get message() {
        return this._message;
    }

    /** Starts recording; new text goes after what is already there. */
    start(lang) {
        if (this._run)
            return;
        this._before = this.text;
        this._final = this._partial = this._reason = this._message = '';

        let proc;
        try {
            proc = Gio.Subprocess.new(this._command(lang),
                Gio.SubprocessFlags.STDIN_PIPE | Gio.SubprocessFlags.STDOUT_PIPE | Gio.SubprocessFlags.STDERR_SILENCE);
        } catch (e) {
            this._set('error', `The dictation helper could not be started: ${e.message}`);
            return;
        }
        const run = {
            stdin: proc.get_stdin_pipe(),
            stdout: new Gio.DataInputStream({base_stream: proc.get_stdout_pipe()}),
            waiting: [],
        };
        this._run = run;
        this._set('loading');
        this._read(run);
    }

    /** Ends the recording. Resolves with the final text, or null if the dictation was thrown away meanwhile. */
    stop() {
        const run = this._run;
        if (!run)
            return Promise.resolve(this.text);
        const done = new Promise(resolve => run.waiting.push(resolve));
        if (this._state !== 'finishing') {
            this._set('finishing');
            try {
                run.stdin.write_all('stop\n', null);
            } catch {
                // the helper is already gone; the reader reports it
            }
        }
        return done;
    }

    /** Ends the helper and forgets the text. */
    discard() {
        const run = this._run;
        this._run = null;
        this._clear();
        if (run) {
            this._close(run);
            run.waiting.forEach(resolve => resolve(null));
        }
    }

    _clear() {
        this._before = this._final = this._partial = this._reason = this._message = '';
        this._state = 'idle';
    }

    _set(state, message = '') {
        this._state = state;
        this._message = message;
        this._onChange();
    }

    // The helper exits, and releases the microphone, when its stdin closes.
    _close(run) {
        try {
            run.stdin.close(null);
        } catch {
            // already closed
        }
    }

    _end(run, state, message) {
        this._run = null;
        this._close(run);
        this._set(state, message);
        run.waiting.forEach(resolve => resolve(this.text));
    }

    _read(run) {
        run.stdout.read_line_async(GLib.PRIORITY_DEFAULT, null, (stream, result) => {
            let line = null;
            try {
                [line] = stream.read_line_finish_utf8(result);
            } catch {
                // treated like the end of the output
            }
            if (this._run !== run)
                return;
            if (line === null) {
                this._end(run, 'error', 'The dictation helper stopped unexpectedly.');
                return;
            }
            let event = {};
            try {
                event = JSON.parse(line);
            } catch {
                // skip a broken line
            }
            this._handle(run, event);
            if (this._run === run)
                this._read(run);
        });
    }

    _handle(run, event) {
        switch (event.type) {
        case 'level':
            this._onLevel(event.v);
            break;
        case 'ready':
            if (this._state === 'loading')
                this._set('recording');
            break;
        case 'text':
            this._final = event.final;
            this._partial = event.partial;
            this._onChange();
            break;
        case 'done':
            this._final = event.text;
            this._partial = '';
            this._reason = event.reason;
            this._end(run, 'idle');
            break;
        case 'error':
            this._end(run, 'error', event.message);
            break;
        }
    }
}
