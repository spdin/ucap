// gjs -m tests/dictation.test.js
import GLib from 'gi://GLib';
import {Dictation} from '../extension/dictation.js';

const loop = new GLib.MainLoop(null, false);
const sleep = ms => new Promise(r => GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => (r(), GLib.SOURCE_REMOVE)));
const alive = tag => GLib.spawn_command_line_sync(`pgrep -fc ${tag}`)[1];
const count = tag => Number(new TextDecoder().decode(alive(tag)));
const equal = (a, b, what) => {
    if (a !== b)
        throw new Error(`${what}: ${JSON.stringify(a)} != ${JSON.stringify(b)}`);
};

// stands in for the helper: partial text, then the final one on "stop"; exits when stdin closes
const fake = tag => () => ['bash', '-c', `: ${tag}
echo '{"type":"level","v":0.5}'; echo '{"type":"ready"}'; echo '{"type":"text","final":"Satu.","partial":"du"}'
while read -r c; do sleep 0.1; echo '{"type":"done","text":"Satu. Dua.","reason":"stop"}'; exit; done`];

const tests = {
    async 'stop gives the final text, not the partial one'() {
        const levels = [];
        const d = new Dictation({command: fake('dw-a'), onLevel: v => levels.push(v)});
        d.start('id');
        equal(d.state, 'loading', 'state');
        await sleep(200);
        equal(d.state, 'recording', 'state');
        equal(d.text, 'Satu. du', 'live text');
        equal(levels[0], 0.5, 'level');
        const [a, b] = await Promise.all([d.stop(), d.stop()]);
        equal(a, 'Satu. Dua.', 'final');
        equal(b, a, 'second stop');
        equal(d.state, 'idle', 'state');
    },
    async 'continuing appends to the earlier text'() {
        const d = new Dictation({command: fake('dw-b')});
        d.start('id');
        await d.stop();
        d.start('id');
        await sleep(200);
        equal(d.text, 'Satu. Dua. Satu. du', 'live');
        equal(await d.stop(), 'Satu. Dua. Satu. Dua.', 'both');
    },
    async 'fast open and close leaves no helper'() {
        const d = new Dictation({command: fake('dw-quick')});
        for (let i = 0; i < 10; i++) {
            d.start('id');
            d.start('id');
            d.discard();
        }
        d.start('id');
        await sleep(300);
        equal(count('dw-quic[k]'), 1, 'helpers while open');
        d.discard();
        await sleep(300);
        equal(count('dw-quic[k]'), 0, 'helpers after close');
        equal(d.text, '', 'text');
    },
    async 'discard while finishing resolves with null'() {
        const d = new Dictation({command: fake('dw-c')});
        d.start('id');
        const p = d.stop();
        d.discard();
        equal(await p, null, 'result');
    },
    async 'a crash keeps the text'() {
        const d = new Dictation({command: () => ['bash', '-c', 'echo \'{"type":"text","final":"Penting.","partial":""}\'; echo rusak; kill -9 $$']});
        d.start('id');
        await sleep(200);
        equal(d.state, 'error', 'state');
        equal(await d.stop(), 'Penting.', 'text');
    },
    async 'a missing helper is an error'() {
        const d = new Dictation({command: () => ['/nonexistent/helper']});
        d.start('id');
        equal(d.state, 'error', 'state');
    },
};

let failed = 0;
(async () => {
    for (const [name, test] of Object.entries(tests)) {
        try {
            await test();
            print(`ok   ${name}`);
        } catch (e) {
            failed++;
            print(`FAIL ${name}: ${e.message}`);
        }
    }
    loop.quit();
})();
loop.run();
imports.system.exit(failed ? 1 : 0);
