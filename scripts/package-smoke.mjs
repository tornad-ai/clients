// Exercise the current sources through an immutable Git subdirectory dependency.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import {
  copyFileSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { execPath } from 'node:process';
import { pathToFileURL } from 'node:url';

const root = resolve(import.meta.dirname, '..');
const temp = mkdtempSync(join(tmpdir(), 'tornad-ui-consumer-'));
const repository = join(temp, 'repository');
const floor = '5.46.4';
const run = (args, cwd) =>
  execFileSync('pnpm', args, { cwd, stdio: 'inherit' });
const write = (directory, file, content) => {
  const path = join(directory, file);
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, content);
};
const workspace = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8'));
const store = execFileSync('pnpm', ['store', 'path'], {
  cwd: root,
  encoding: 'utf8',
}).trim();
const app = `<script lang="ts">
  import { AvailabilityBar, CatalogTable, DetailPane, EmptyState, InstalledRow, ModelCard, ModelRow, NavItem, ProgressBar, SourceRow, Switch, TaskFilter, TransferRow } from '@tornad/ui';
  import type { Installed, SearchHit, SourceView } from '@tornad/ui/types';
  import '@tornad/ui/tokens.css';
  const model: SearchHit = {
    source: 'smoke', id: 'a'.repeat(64), publisher: null, source_info: { name: null, homepage: null, ping_url: null, takedown_url: null },
    entry: { published: 1, providers: [], metadata: null, manifest: {
      v: 1, name: 'smoke/ssr-model', version: '1', description: 'Rendered by the server', license: 'MIT',
      files: [{ path: 'model.gguf', size: 1234, hash: 'b'.repeat(64) }]
    } }
  };
  const installed: Installed = { id: model.id, manifest: model.entry.manifest, path: '/models/smoke/ssr-model/1', managed: true };
  const source: SourceView = { name: 'smoke', public_key: 'c'.repeat(64), enabled: true, priority: 0, sequence: 1, info: { name: null, homepage: null, ping_url: null, takedown_url: null } };
</script>
<h1>Git consumer</h1>
<CatalogTable models={[model]} onselect={() => {}} />
<ModelCard {model} onselect={() => {}} /><DetailPane {model} seeders={2} parts={[2, 0]} oninstall={() => {}} />
<table><tbody><ModelRow {model} onselect={() => {}} oninstall={() => {}} /></tbody></table>
<InstalledRow model={installed} shared={true} status="Ready" ontoggleshare={() => {}} />
<SourceRow {source} ontoggle={() => {}} onmove={() => {}} />
<AvailabilityBar /><EmptyState title="Empty" description="No models" /><NavItem label="Catalog" href="/" />
<ProgressBar label="Download" bytes={0} /><Switch label="Sharing" checked={false} ontoggle={() => {}} />
<TaskFilter onselect={() => {}} /><TransferRow event={{type:'started',name:'weights',size:100}} />`;

try {
  // A disposable commit includes uncommitted review fixes without touching branch history.
  const files = execFileSync(
    'git',
    [
      'ls-files',
      '-z',
      '--cached',
      '--others',
      '--exclude-standard',
      '--',
      'packages/ui',
      'package.json',
      'pnpm-workspace.yaml',
      'pnpm-lock.yaml',
      '.npmrc',
    ],
    { cwd: root, encoding: 'utf8' },
  )
    .split('\0')
    .filter(Boolean);
  for (const file of files) {
    const destination = join(repository, file);
    mkdirSync(dirname(destination), { recursive: true });
    copyFileSync(join(root, file), destination);
  }
  const git = (...args) =>
    execFileSync('git', args, { cwd: repository, encoding: 'utf8' });
  git('init', '--quiet', '--initial-branch=main');
  git('add', '.');
  const hooks = join(temp, 'empty-hooks');
  mkdirSync(hooks);
  git(
    '-c',
    `core.hooksPath=${hooks}`,
    '-c',
    'commit.gpgsign=false',
    '-c',
    'user.name=Package smoke',
    '-c',
    'user.email=package-smoke@example.invalid',
    'commit',
    '--quiet',
    '-m',
    'Package fixture',
  );
  const sha = git('rev-parse', 'HEAD').trim();
  const dependency = `git+${pathToFileURL(repository).href}#${sha}&path:packages/ui`;
  const common = [
    'vite',
    '@sveltejs/vite-plugin-svelte',
    'typescript',
    'svelte-check',
    '@types/node',
  ];
  for (const kind of ['vite', 'sveltekit']) {
    const directory = join(temp, kind);
    const names =
      kind === 'sveltekit'
        ? [...common, '@sveltejs/kit', '@sveltejs/adapter-node']
        : common;
    const devDependencies = {
      ...Object.fromEntries(
        names.map((name) => [name, workspace.devDependencies[name]]),
      ),
      svelte: floor,
    };
    write(
      directory,
      'package.json',
      JSON.stringify({
        name: `tornad-${kind}-consumer`,
        private: true,
        type: 'module',
        dependencies: { '@tornad/ui': dependency },
        devDependencies,
      }),
    );
    const compilerOptions = {
      target: 'ES2022',
      module: 'ESNext',
      moduleResolution: 'Bundler',
      strict: true,
      skipLibCheck: true,
      verbatimModuleSyntax: true,
      noEmit: true,
    };
    if (kind === 'vite') {
      write(
        directory,
        'index.html',
        '<html lang="en"><head><title>Consumer</title></head><body><div id="app"></div><script type="module" src="/main.ts"></script></body></html>',
      );
      write(
        directory,
        'main.ts',
        "import { mount } from 'svelte'; import App from './App.svelte'; mount(App, { target: document.getElementById('app')! });",
      );
      write(
        directory,
        'vite.config.mjs',
        "import { defineConfig } from 'vite'; import { svelte } from '@sveltejs/vite-plugin-svelte'; export default defineConfig({plugins:[svelte()]});",
      );
      write(
        directory,
        'svelte.config.js',
        "import { vitePreprocess } from '@sveltejs/vite-plugin-svelte'; export default {preprocess:vitePreprocess()};",
      );
      write(
        directory,
        'tsconfig.json',
        JSON.stringify({ compilerOptions, include: ['*.ts', '*.svelte'] }),
      );
      write(directory, 'App.svelte', app);
    } else {
      write(
        directory,
        'vite.config.mjs',
        "import { defineConfig } from 'vite'; import { sveltekit } from '@sveltejs/kit/vite'; export default defineConfig({plugins:[sveltekit()]});",
      );
      write(
        directory,
        'svelte.config.js',
        "import adapter from '@sveltejs/adapter-node'; import { vitePreprocess } from '@sveltejs/vite-plugin-svelte'; export default {preprocess:vitePreprocess(), kit:{adapter:adapter()}};",
      );
      write(
        directory,
        'tsconfig.json',
        JSON.stringify({
          extends: './.svelte-kit/tsconfig.json',
          compilerOptions,
        }),
      );
      write(
        directory,
        'src/app.html',
        '<!doctype html><html lang="en"><head><meta charset="utf-8" />%sveltekit.head%</head><body><div>%sveltekit.body%</div></body></html>',
      );
      write(directory, 'src/routes/+page.svelte', app);
      write(
        directory,
        'verify-ssr.mjs',
        `import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { handler } from './build/handler.js';
const server = createServer(handler);
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
try {
  const response = await fetch('http://127.0.0.1:' + server.address().port);
  assert.equal(response.status, 200);
  const html = await response.text();
  for (const content of ['Git consumer', 'Rendered by the server', 'Installed model smoke/ssr-model', '/models/smoke/ssr-model/1', '2 reported seeders', 'aria-checked="true"']) assert.ok(html.includes(content), 'Missing SSR content: ' + content);
  console.log('SvelteKit SSR: non-empty catalog, details, availability and installed sharing rendered');
} finally { await new Promise(resolve => server.close(resolve)); }
`,
      );
    }
    run(
      [
        'install',
        '--prefer-offline',
        '--store-dir',
        store,
        '--ignore-workspace',
        '--ignore-scripts',
        '--no-frozen-lockfile',
      ],
      directory,
    );
    assert.equal(
      JSON.parse(
        readFileSync(
          join(directory, 'node_modules/svelte/package.json'),
          'utf8',
        ),
      ).version,
      floor,
    );
    assert.ok(
      readFileSync(
        join(directory, 'node_modules/@tornad/ui/src/lib/CatalogTable.svelte'),
        'utf8',
      ).includes('$props()'),
      'Expected unbuilt Svelte sources',
    );
    for (const license of ['LICENSE-APACHE', 'LICENSE-MIT'])
      assert.ok(
        readFileSync(
          join(directory, 'node_modules/@tornad/ui', license),
          'utf8',
        ).length > 1000,
      );
    if (kind === 'sveltekit') run(['exec', 'svelte-kit', 'sync'], directory);
    run(
      [
        'exec',
        'svelte-check',
        '--tsconfig',
        './tsconfig.json',
        '--fail-on-warnings',
      ],
      directory,
    );
    run(['exec', 'vite', 'build'], directory);
    if (kind === 'sveltekit')
      execFileSync(execPath, ['verify-ssr.mjs'], {
        cwd: directory,
        stdio: 'inherit',
      });
  }
} finally {
  rmSync(temp, { recursive: true, force: true });
}
