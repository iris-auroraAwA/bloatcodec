# BloatCodec web interface — third-party notices

`web/motion.js` is a local browser bundle of the following unmodified npm distributions,
built with esbuild. The adapter in `motion-entry.js` re-exports Motion and BezierEasing and
registers NumberFlow's `<number-flow>` custom element. No components use a remote script or runtime CDN.

| Project | Version (npm) | License | Copyright |
|---|---|---|---|
| Motion (`motion`, with `framer-motion`, `motion-dom`, `motion-utils`) | 15.0.3 (transitive packages as resolved by npm) | MIT | © 2024 Motion B.V. |
| NumberFlow (`number-flow`) | 0.6.2 | MIT | © 2024 Maxwell Barvian |
| bezier-easing | 3.2.0 | MIT | © 2014 Gaëtan Renaudeau |

Source repositories: https://github.com/motiondivision/motion · https://github.com/barvian/number-flow · https://github.com/gre/bezier-easing

## MIT License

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

The original license texts are also available in the installed npm packages used to build `motion.js`.
