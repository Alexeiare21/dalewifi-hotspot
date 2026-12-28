// Sirve ui/ con datos de ejemplo para revisar la interfaz: http://localhost:4173/?on
const { createServer } = require("http"), fs = require("fs"), path = require("path");
const root = path.join(__dirname, "../ui"), types = { ".html": "text/html", ".css": "text/css", ".js": "text/javascript" };
createServer((q, r) => {
  const f = path.join(root, path.basename(new URL(q.url, "http://x").pathname) || "index.html");
  fs.readFile(f, (e, b) => { r.writeHead(e ? 404 : 200, { "content-type": types[path.extname(f)] || "text/plain" }); r.end(b); });
}).listen(4173, "127.0.0.1");
