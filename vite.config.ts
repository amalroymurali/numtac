import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { defineConfig, type Plugin } from 'vite'
import { svelte } from '@sveltejs/vite-plugin-svelte'

const SAMPLE_STUDY = fileURLToPath(new URL('./samples/demo-study', import.meta.url))

/**
 * Dev-only stand-in for the Rust plot server, so `demo.html` can exercise the
 * Plots pane in a plain browser. Mirrors `/plots/<chapter>/<file>` and refuses
 * anything that is not inside a chapter's `plots/` folder.
 */
function samplePlots(): Plugin {
  return {
    name: 'numtac-sample-plots',
    apply: 'serve',
    configureServer(server) {
      // connect's request/response types are not exported by Vite here.
      // `/dashboard/<chapter>` mirrors the Rust route that serves the root
      // `dashboard.html` of a chapter.
      server.middlewares.use('/dashboard', (request: any, response: any) => {
        const url = decodeURIComponent((request.url ?? '/').split('?')[0] ?? '/')
        const chapter = url.split('/').filter((segment: string) => segment.length > 0)[0]

        if (!chapter || chapter.startsWith('.') || chapter.includes('/') || chapter.includes('\\')) {
          response.statusCode = 400
          response.end('bad request')
          return
        }

        const root = path.resolve(SAMPLE_STUDY)
        const file = path.resolve(root, chapter, 'dashboard.html')

        if (!file.startsWith(root + path.sep)) {
          response.statusCode = 403
          response.end('forbidden')
          return
        }

        fs.readFile(file, (error: any, data: any) => {
          if (error) {
            response.statusCode = 404
            response.end('not found')
            return
          }
          response.setHeader('Content-Type', 'text/html; charset=utf-8')
          response.end(data)
        })
      })

      server.middlewares.use('/plots', (request: any, response: any) => {
        const url = decodeURIComponent((request.url ?? '/').split('?')[0] ?? '/')
        const segments = url.split('/').filter((segment) => segment.length > 0)
        const [chapter, ...rest] = segments

        if (!chapter || chapter.startsWith('.') || rest.length === 0) {
          response.statusCode = 400
          response.end('bad request')
          return
        }

        const plotsRoot = path.resolve(SAMPLE_STUDY, chapter, 'plots')

        // `_index.json` mirrors the Rust `list_plots` command for the harness.
        if (rest.length === 1 && rest[0] === '_index.json') {
          fs.readdir(plotsRoot, { withFileTypes: true }, (error: any, dirents: any) => {
            if (error) {
              response.statusCode = 404
              response.end('[]')
              return
            }
            const entries = dirents
              .filter((dirent: any) => dirent.isFile() && !dirent.name.startsWith('.'))
              .map((dirent: any) => {
                const stat = fs.statSync(path.join(plotsRoot, dirent.name))
                return {
                  name: dirent.name,
                  bytes: stat.size,
                  modifiedAtMs: Math.round(stat.mtimeMs),
                }
              })
            response.setHeader('Content-Type', 'application/json')
            response.end(JSON.stringify(entries))
          })
          return
        }

        const file = path.resolve(plotsRoot, ...rest)

        if (!file.startsWith(plotsRoot + path.sep)) {
          response.statusCode = 403
          response.end('forbidden')
          return
        }

        fs.readFile(file, (error: any, data: any) => {
          if (error) {
            response.statusCode = 404
            response.end('not found')
            return
          }
          const type = file.endsWith('.html') || file.endsWith('.htm')
            ? 'text/html; charset=utf-8'
            : file.endsWith('.svg')
              ? 'image/svg+xml'
              : file.endsWith('.png')
                ? 'image/png'
                : file.endsWith('.jpg') || file.endsWith('.jpeg')
                  ? 'image/jpeg'
                  : file.endsWith('.webp')
                    ? 'image/webp'
                    : file.endsWith('.gif')
                      ? 'image/gif'
                      : 'application/octet-stream'
          response.setHeader('Content-Type', type)
          response.end(data)
        })
      })
    },
  }
}

// Tauri expects a fixed port and never falls back to another one.
export default defineConfig({
  plugins: [svelte(), samplePlots()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: {
      // Rust sources are rebuilt by cargo, not by Vite.
      ignored: ['**/src-tauri/**'],
    },
  },
  envPrefix: ['VITE_', 'TAURI_'],
  build: {
    target: 'safari15',
    minify: 'esbuild',
    sourcemap: true,
  },
})
