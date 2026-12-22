# Third-party software notices

`Digimon Re:Digitize Re:Code` incorporates open-source components under the licenses below. No copyrighted game code or assets from *Digimon World Re:Digitize Decode* are distributed in this repository.

## Static recompilation ABI and 3DS runtime libraries (`vendor/3dsrecomp`, `vendor/zakuro`)

MIT License

Copyright (c) 2026 fearkov

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## Rust standard library, Cargo crates, and LLVM runtime

- The Rust standard library and Cargo crate dependencies locked in `app/Cargo.lock` (including `winit`, `egui`, `cpal`, `gilrs`, `naga`, `glutin`, `image`, `serde`, `toml`, `sha2`, and `libloading`) are licensed by their respective authors under the `MIT` or `Apache-2.0` licenses.
- Native C and Rust builds linked with LLVM/Clang incorporate compiler runtime components licensed by the LLVM Project under `Apache-2.0 WITH LLVM-exception`.
