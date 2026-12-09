// WebSocket bridge for the wasm build (see the `sock` module in src/net.rs).
(function () {
    let ws = null, inbox = [], closed = false, outbox = [];
    const enc = new TextEncoder(), dec = new TextDecoder();
    const str = (ptr, len) => dec.decode(new Uint8Array(wasm_memory.buffer, ptr, len));
    miniquad_add_plugin({
        name: "neon_ws",
        version: 1,
        register_plugin: function (importObject) {
            const env = importObject.env;
            env.neon_ws_open = function (ptr, len) {
                if (ws) ws.close();
                inbox = []; outbox = []; closed = false;
                try {
                    ws = new WebSocket(str(ptr, len));
                } catch (e) {
                    closed = true;
                    return;
                }
                const me = ws;
                ws.onopen = () => { outbox.forEach(m => me.send(m)); outbox = []; };
                ws.onmessage = (e) => { if (me === ws) inbox.push(enc.encode(e.data)); };
                ws.onclose = () => { if (me === ws) closed = true; };
            };
            env.neon_ws_send = function (ptr, len) {
                if (!ws) return;
                const m = str(ptr, len);
                if (ws.readyState === WebSocket.OPEN) ws.send(m); else outbox.push(m);
            };
            env.neon_ws_close = function () { if (ws) ws.close(); ws = null; };
            env.neon_ws_next_len = function () {
                if (inbox.length) return inbox[0].length;
                return closed ? -2 : -1;
            };
            env.neon_ws_take = function (ptr) {
                const m = inbox.shift();
                new Uint8Array(wasm_memory.buffer, ptr, m.length).set(m);
            };
        },
    });
})();
