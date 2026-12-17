import js from '@eslint/js';
import ts from 'typescript-eslint';
import svelte from 'eslint-plugin-svelte';
import globals from 'globals';
export default [
  {
    ignores: [
      '**/node_modules/**',
      '**/dist/**',
      'target/**',
      'packages/ui/src/generated/**',
      'apps/studio/src-tauri/gen/**',
    ],
  },
  {
    files: ['packages/ui/demo/**/*'],
    languageOptions: { globals: { window: 'readonly', document: 'readonly' } },
  },
  {
    files: ['apps/studio/src/**/*'],
    languageOptions: { globals: globals.browser },
  },
  js.configs.recommended,
  ...ts.configs.recommended,
  ...svelte.configs['flat/recommended'],
  {
    files: ['**/*.svelte'],
    languageOptions: { parserOptions: { parser: ts.parser } },
  },
  {
    files: ['packages/ui/**/*.svelte'],
    // Shared components accept host-resolved links; the gallery uses plain Vite.
    rules: { 'svelte/no-navigation-without-resolve': 'off' },
  },
  {
    files: ['packages/ui/src/**/*.{ts,svelte}'],
    rules: {
      'no-restricted-globals': [
        'error',
        'fetch',
        'XMLHttpRequest',
        'WebSocket',
      ],
      'no-restricted-imports': [
        'error',
        {
          patterns: [
            '@tauri-apps/*',
            'svelte/store',
            'node:*',
            'fs',
            '*axios*',
          ],
        },
      ],
      'no-restricted-syntax': [
        'error',
        {
          selector: "CallExpression[callee.property.name='fetch']",
          message: 'UI receives data through props.',
        },
        {
          selector: "CallExpression[callee.name='invoke']",
          message: 'UI emits intents through callbacks.',
        },
      ],
    },
  },
];
