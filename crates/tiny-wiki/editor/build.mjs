// Bundles src/editor.js into ../assets/editor.js and ../assets/editor.css
// (vendored, served by the app). Run after changing src/ or upgrading
// Milkdown:  cd crates/tiny-wiki/editor && npm ci && npm run build
import { build } from 'esbuild'

await build({
  entryPoints: { editor: 'src/editor.js' },
  outdir: '../assets',
  bundle: true,
  minify: true,
  format: 'iife',
  target: ['es2022'],
  legalComments: 'linked',
  loader: { '.svg': 'text', '.woff2': 'dataurl', '.woff': 'dataurl', '.ttf': 'dataurl' },
  logLevel: 'info',
})
