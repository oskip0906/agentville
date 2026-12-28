// Maintainer-only build. The desktop binary embeds index.html as checked in.
import { readFileSync, writeFileSync } from 'node:fs'
import { buildSync } from 'esbuild'
import { strictEqual } from 'node:assert'

const code = buildSync({
  entryPoints: ['src/main.js'],
  bundle: true,
  format: 'iife',
  target: 'es2020',
  // Keep embedded shader strings escaped in the generated file.
  supported: { 'template-literal': false },
  minify: true,
  legalComments: 'none',
  charset: 'utf8',
  write: false,
}).outputFiles[0].text
const notice = readFileSync('node_modules/three/LICENSE', 'utf8')
const html = readFileSync('src/page.html', 'utf8').replace(
  '<!-- bundle -->',
  () => '<script>/* Three.js\n' + notice + '*/\n' + code + '</script>',
)
if (process.argv.includes('--check'))
  strictEqual(html === readFileSync('index.html', 'utf8'), true, 'Rebuild town3d/index.html')
else writeFileSync('index.html', html)
