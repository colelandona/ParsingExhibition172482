# Parsing visualizer

Two interactive algorithm visualizers, written in Rust with
[macroquad](https://macroquad.rs). Runs natively and in the browser (WebAssembly).

- **Shunting-yard** (`F1`): infix to postfix, token by token, with the operator
  stack and output queue animated.
- **Java parser** (`F2`): type or paste Java and watch a recursive-descent /
  Pratt parser build the parse tree, with the rule stack and lookahead shown.

## Host it on GitHub Pages

1. Create a repository and push this folder to its `main` branch.
2. In the repo go to **Settings → Pages → Build and deployment → Source** and
   choose **GitHub Actions**.
3. The workflow in `.github/workflows/pages.yml` builds the WebAssembly bundle and
   deploys it. When it finishes the app is live at
   `https://<your-username>.github.io/<repo-name>/`.

Every later push to `main` redeploys automatically.

## Build the web version locally

```bash
rustup update stable           # needs Rust 1.87+
./build_web.sh                 # writes ./dist
python3 -m http.server -d dist 8000
# open http://localhost:8000
```

The `.wasm` file has to be served over HTTP (opening `index.html` from disk won't
work), and it needs a desktop browser with a keyboard.

## Run natively

```bash
cargo run --release                          # shunting-yard mode
cargo run --release -- "(1 + 2) * 3 ^ 2"     # your own expression
cargo run --release -- --java examples/Foo.java   # Java mode with a file
cat examples/Foo.java | cargo run --release -- --java -
cargo test
```

## Controls

| | Shunting-yard | Java parser |
|---|---|---|
| Step forward / back | Space, Right / Left | Space, Right / Left (editor unfocused), PageDown / PageUp (anywhere) |
| Auto-play | A | A |
| Speed | Up / Down | Up / Down |
| Reset / jump | R, Home, End | R, Home, End |
| Edit input | E (expression box) | click the code and type |
| Next token | | T |
| Fit / pan / zoom | | F, drag, mouse wheel |

`F1` / `F2` (or the tabs at the top left) switch modes.

## Java subset

Classes, fields, methods, constructors, generics, `if`, `while`, `do`, `for`,
for-each, `return`, `break`, `continue`, `throw`, casts, `new`, calls, and the full
Java operator-precedence table. Interfaces, enums, `switch`, `try` and lambdas
report "not supported" rather than being misparsed.
