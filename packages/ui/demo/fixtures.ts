import type { SearchHit, SourceView, Task } from '../src/generated';

export const models: SearchHit[] = [
  [
    'Qwen/Qwen-Image-2.1',
    'image',
    20000000000,
    'An image model for detailed generation and precise editing.',
    ['safetensors'],
    [],
  ],
  [
    'huihui-ai/Qwen3-32B-abliterated',
    'text-generation',
    65500000000,
    'An abliterated Qwen3 model. Open weights for local text generation.',
    ['safetensors'],
    ['uncensored'],
  ],
  [
    'bartowski/Qwen3-32B-abliterated-GGUF',
    'text-generation',
    19800000000,
    'Quantized weights for local inference with llama.cpp.',
    ['gguf'],
    ['uncensored'],
  ],
  [
    'Wan-AI/Wan2.2-T2V-A14B',
    'video',
    28500000000,
    'Text-to-video generation with a mixture-of-experts architecture.',
    ['safetensors'],
    [],
  ],
  [
    'black-forest-labs/FLUX.1-dev',
    'image',
    23800000000,
    'A flow transformer for high-quality image generation.',
    ['safetensors'],
    [],
  ],
  [
    'hexgrad/Kokoro-82M',
    'speech',
    328000000,
    'Compact, expressive speech synthesis for local applications.',
    ['onnx'],
    [],
  ],
].map((row, index) => {
  const [name, task, size, description, formats, tags] = row as [
    string,
    Task,
    number,
    string,
    string[],
    string[],
  ];
  return {
    source: 'community',
    id: (index + 1).toString(16).repeat(64),
    publisher: { display_name: name.split('/')[0] ?? '', kind: 'mirror' },
    source_info: {
      name: 'Community catalog',
      homepage: null,
      ping_url: null,
      takedown_url: null,
    },
    entry: {
      published: index + 1,
      providers: [],
      manifest: {
        v: 1,
        name,
        version: '1.0',
        license: 'Apache-2.0',
        description,
        files: [
          { path: 'model.safetensors', size, hash: 'a'.repeat(64) },
          { path: 'README.md', size: 2048, hash: 'b'.repeat(64) },
        ],
      },
      metadata: {
        task,
        tags,
        formats,
        parameters: null,
        min_memory_bytes: null,
        readme_path: 'README.md',
      },
    },
  };
});
export const source: SourceView = {
  name: 'community',
  public_key: 'a'.repeat(64),
  enabled: true,
  priority: 0,
  sequence: 42,
  info: {
    name: 'Community catalog',
    homepage: null,
    ping_url: null,
    takedown_url: null,
  },
};
export const components = [
  'CatalogTable',
  'InstalledRow',
  'ModelRow',
  'ModelCard',
  'DetailPane',
  'AvailabilityBar',
  'TaskFilter',
  'SourceRow',
  'Switch',
  'ProgressBar',
  'TransferRow',
  'NavItem',
  'EmptyState',
] as const;
/** Demo-only adapter. Production apps supply results from their own data adapter. */
export function filterModels(
  models: readonly SearchHit[],
  query: string,
  task: Task | null,
): SearchHit[] {
  const needle = query.toLowerCase().trim();
  return models.filter(
    (model) =>
      (!task || model.entry.metadata?.task === task) &&
      [
        model.entry.manifest.name,
        model.entry.manifest.description,
        ...(model.entry.metadata?.tags ?? []),
      ].some((text) => text.toLowerCase().includes(needle)),
  );
}
