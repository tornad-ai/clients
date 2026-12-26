import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/svelte';
import {
  CatalogTable,
  InstalledRow,
  ModelCard,
  DetailPane,
  AvailabilityBar,
  TaskFilter,
  SourceRow,
  Switch,
  ProgressBar,
  TransferRow,
  NavItem,
  EmptyState,
} from '../src';
import CatalogHarness from './CatalogHarness.svelte';
import RowHarness from './RowHarness.svelte';
import { models, source } from '../demo/fixtures';
const model = models[1]!;

describe('CatalogTable', () => {
  it('selects a model and emits install without also selecting it', async () => {
    const onselect = vi.fn(),
      oninstall = vi.fn();
    render(CatalogTable, { models, onselect, oninstall });
    await userEvent.click(
      screen.getByRole('button', { name: model.entry.manifest.name }),
    );
    expect(onselect).toHaveBeenCalledExactlyOnceWith(model);
    await userEvent.click(
      screen.getByRole('button', {
        name: `Install ${model.entry.manifest.name}`,
      }),
    );
    expect(oninstall).toHaveBeenCalledExactlyOnceWith(model);
    expect(onselect).toHaveBeenCalledTimes(1);
  });
  it('renders an actionable empty state', () => {
    render(CatalogTable, { models: [], onselect: vi.fn(), oninstall: vi.fn() });
    expect(
      screen.getByRole('heading', { name: 'No models found' }),
    ).toBeVisible();
  });
  it('updates selection and installed controls through props', async () => {
    const view = render(CatalogTable, {
      models: [model],
      selected: null,
      onselect: vi.fn(),
      oninstall: vi.fn(),
    });
    await view.rerender({
      selected: model,
      installed: [
        {
          id: model.id,
          manifest: model.entry.manifest,
          path: '/models/demo',
          managed: true,
        },
      ],
    });
    expect(
      screen.getByRole('button', { name: model.entry.manifest.name }),
    ).toHaveAttribute('aria-current', 'true');
    expect(
      screen.getByRole('button', {
        name: `Installed ${model.entry.manifest.name}`,
      }),
    ).toBeDisabled();
  });
});
describe('ModelRow', () => {
  it('preserves table semantics and emits the selected model', async () => {
    const onselect = vi.fn();
    render(RowHarness, { model, onselect, oninstall: vi.fn() });
    expect(screen.getAllByRole('cell')).toHaveLength(4);
    await userEvent.click(
      screen.getByRole('button', { name: model.entry.manifest.name }),
    );
    expect(onselect).toHaveBeenCalledExactlyOnceWith(model);
  });
  it('does not reinstall an installed model', async () => {
    const oninstall = vi.fn();
    render(RowHarness, {
      model,
      onselect: vi.fn(),
      oninstall,
      installed: true,
    });
    await userEvent.click(
      screen.getByRole('button', {
        name: `Installed ${model.entry.manifest.name}`,
      }),
    );
    expect(oninstall).not.toHaveBeenCalled();
  });
});
describe('ModelCard', () => {
  it('displays metadata and emits a selection', async () => {
    const onselect = vi.fn();
    render(ModelCard, { model, onselect });
    expect(screen.getByText('uncensored')).toBeVisible();
    expect(screen.getByText('Text generation')).toBeVisible();
    await userEvent.click(screen.getByRole('button'));
    expect(onselect).toHaveBeenCalledExactlyOnceWith(model);
  });
  it('renders untrusted descriptions as text', () => {
    render(ModelCard, {
      model: {
        ...model,
        entry: {
          ...model.entry,
          manifest: {
            ...model.entry.manifest,
            description: '<img src=x onerror=alert(1)>',
          },
        },
      },
      onselect: vi.fn(),
    });
    expect(screen.getByText('<img src=x onerror=alert(1)>')).toBeVisible();
    expect(screen.queryByRole('img')).not.toBeInTheDocument();
  });
});
describe('DetailPane', () => {
  it('uses the generated model shape and delegates file and install intents', async () => {
    const oninstall = vi.fn(),
      onfile = vi.fn();
    render(DetailPane, { model, oninstall, onfile });
    expect(screen.getByText(`tornad:${model.id}`)).toBeVisible();
    expect(screen.getByText('Availability unknown')).toBeVisible();
    await userEvent.click(
      screen.getByRole('button', { name: 'Install model' }),
    );
    expect(oninstall).toHaveBeenCalledExactlyOnceWith(model);
    await userEvent.click(screen.getByRole('button', { name: 'README.md' }));
    expect(onfile).toHaveBeenCalledExactlyOnceWith(
      model.entry.manifest.files[1],
    );
  });
  it('handles legacy records without metadata or publisher information', () => {
    render(DetailPane, {
      model: {
        ...model,
        publisher: null,
        entry: { ...model.entry, metadata: null },
      },
      oninstall: vi.fn(),
    });
    expect(screen.getByText('Unknown task')).toBeVisible();
  });
});
describe('AvailabilityBar', () => {
  it('exposes missing and unknown parts without implying complete availability', () => {
    render(AvailabilityBar, { seeders: 2, parts: [3, 0, null] });
    expect(screen.getByRole('img')).toHaveAccessibleName(
      'Part 1: 3 reported seeders; Part 2: No known seeders; Part 3: Availability unknown',
    );
  });

  it.each([
    [null, 'Availability unknown'],
    [0, 'No known seeders'],
    [1, '1 reported seeder'],
    [128, '128 reported seeders'],
  ] as const)('distinguishes %s from unavailable', (seeders, label) => {
    render(AvailabilityBar, { seeders });
    expect(screen.getByText(label)).toBeVisible();
  });
});
describe('TaskFilter', () => {
  it('emits enum values and reset while remaining controlled', async () => {
    const onselect = vi.fn();
    render(TaskFilter, { selected: 'image', onselect });
    await userEvent.click(screen.getByRole('button', { name: 'Speech' }));
    expect(onselect).toHaveBeenLastCalledWith('speech');
    expect(screen.getByRole('button', { name: 'Image' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
    await userEvent.click(screen.getByRole('button', { name: 'All tasks' }));
    expect(onselect).toHaveBeenLastCalledWith(null);
  });
});
describe('SourceRow', () => {
  it('displays accepted sequence without claiming the source is online', async () => {
    const onmove = vi.fn(),
      ontoggle = vi.fn();
    render(SourceRow, { source, canMoveUp: false, onmove, ontoggle });
    expect(screen.getByText('Saved catalog · sequence 42')).toBeVisible();
    expect(
      screen.getByRole('button', { name: 'Move community up' }),
    ).toBeDisabled();
    await userEvent.click(
      screen.getByRole('button', { name: 'Move community down' }),
    );
    expect(onmove).toHaveBeenCalledExactlyOnceWith(source, 'down');
    await userEvent.click(screen.getByRole('switch'));
    expect(ontoggle).toHaveBeenCalledExactlyOnceWith(source, false);
  });
});
describe('Switch', () => {
  it('can be operated from the keyboard', async () => {
    const ontoggle = vi.fn();
    render(Switch, { label: 'Sharing', checked: false, ontoggle });
    await userEvent.tab();
    expect(screen.getByRole('switch')).toHaveFocus();
    await userEvent.keyboard(' ');
    expect(ontoggle).toHaveBeenCalledExactlyOnceWith(true);
  });

  it('emits a toggle but waits for updated props', async () => {
    const ontoggle = vi.fn();
    const view = render(Switch, { label: 'Sharing', checked: false, ontoggle });
    const control = screen.getByRole('switch', { name: 'Sharing' });
    await userEvent.click(control);
    expect(ontoggle).toHaveBeenCalledExactlyOnceWith(true);
    expect(control).toHaveAttribute('aria-checked', 'false');
    await view.rerender({ checked: true });
    expect(control).toHaveAttribute('aria-checked', 'true');
  });
  it('does not emit while disabled', async () => {
    const ontoggle = vi.fn();
    render(Switch, {
      label: 'Sharing',
      checked: false,
      disabled: true,
      ontoggle,
    });
    await userEvent.click(screen.getByRole('switch'));
    expect(ontoggle).not.toHaveBeenCalled();
  });
});
describe('ProgressBar', () => {
  it('clamps overreported bytes for accessible progress', () => {
    render(ProgressBar, { label: 'Download', bytes: 120, total: 100 });
    expect(screen.getByRole('progressbar')).toHaveAttribute(
      'aria-valuenow',
      '100',
    );
  });
  it('keeps unknown totals indeterminate', () => {
    render(ProgressBar, { label: 'Download', bytes: 20 });
    expect(screen.getByRole('progressbar')).not.toHaveAttribute(
      'aria-valuenow',
    );
    expect(screen.getByRole('progressbar')).toHaveAttribute(
      'aria-valuetext',
      'Total size unknown',
    );
  });
});
describe('TransferRow', () => {
  it('accepts actual CLI progress events and emits cancel', async () => {
    const oncancel = vi.fn();
    render(TransferRow, {
      event: { type: 'progress', name: 'model.gguf', bytes: 20 },
      total: 100,
      oncancel,
    });
    expect(screen.getByRole('progressbar')).toHaveAttribute(
      'aria-valuenow',
      '20',
    );
    await userEvent.click(
      screen.getByRole('button', { name: 'Cancel model.gguf' }),
    );
    expect(oncancel).toHaveBeenCalledOnce();
  });
  it('removes cancel and progress when a verified completion arrives', async () => {
    const view = render(TransferRow, {
      event: { type: 'started', name: 'model.gguf', size: 100 },
      oncancel: vi.fn(),
    });
    await view.rerender({ event: { type: 'finished', name: 'model.gguf' } });
    expect(screen.queryByRole('button')).not.toBeInTheDocument();
    expect(screen.queryByRole('progressbar')).not.toBeInTheDocument();
    expect(screen.getByText('Transfer verified')).toBeVisible();
  });
});
describe('NavItem', () => {
  it('exposes the current page and destination', () => {
    render(NavItem, {
      label: 'Transfers',
      href: '/transfers',
      active: true,
      count: 2,
    });
    const link = screen.getByRole('link', { name: 'Transfers, 2' });
    expect(link).toHaveAttribute('href', '/transfers');
    expect(link).toHaveAttribute('aria-current', 'page');
  });
});
describe('EmptyState', () => {
  it('offers a labeled recovery action', async () => {
    const onaction = vi.fn();
    render(EmptyState, {
      title: 'No models',
      description: 'Add a source first.',
      actionLabel: 'Add source',
      onaction,
    });
    await userEvent.click(screen.getByRole('button', { name: 'Add source' }));
    expect(onaction).toHaveBeenCalledOnce();
  });
});

describe('configurable catalog columns', () => {
  it('omits installation headers and cells without an install callback', () => {
    render(CatalogTable, { models: [model], onselect: vi.fn() });
    expect(
      screen.getAllByRole('columnheader').map((cell) => cell.textContent),
    ).toEqual(['Model', 'Task', 'Size']);
    expect(screen.getAllByRole('cell')).toHaveLength(3);
    expect(
      screen.queryByRole('button', { name: /^Install / }),
    ).not.toBeInTheDocument();
  });
  it('orders built-in columns and uses the parameter count', () => {
    render(CatalogTable, {
      models: [
        {
          ...model,
          entry: {
            ...model.entry,
            metadata: { ...model.entry.metadata!, parameters: 32_000_000_000 },
          },
        },
      ],
      columns: ['parameters', 'model'],
      onselect: vi.fn(),
    });
    expect(
      screen.getAllByRole('columnheader').map((cell) => cell.textContent),
    ).toEqual(['Params', 'Model']);
    expect(screen.getAllByRole('cell')).toHaveLength(2);
    expect(screen.getAllByRole('cell')[0]).toHaveTextContent('32,000,000,000');
  });
  it('accepts host-owned downloads, seeders and updated columns', () => {
    render(CatalogHarness, { model });
    expect(
      screen.getAllByRole('columnheader').map((cell) => cell.textContent),
    ).toEqual(['Model', 'Downloads', 'Seeders', 'Updated']);
    expect(
      screen
        .getAllByRole('cell')
        .slice(1)
        .map((cell) => cell.textContent?.trim()),
    ).toEqual(['123 downloads', '7 seeders', '2026-10-28']);
  });
  it('marks only the current model without a toggle-button role', async () => {
    const view = render(CatalogTable, {
      models: [model],
      selected: model,
      onselect: vi.fn(),
    });
    const button = screen.getByRole('button', {
      name: model.entry.manifest.name,
    });
    expect(button).toHaveAttribute('aria-current', 'true');
    expect(button).not.toHaveAttribute('aria-pressed');
    await view.rerender({ selected: null });
    expect(button).not.toHaveAttribute('aria-current');
  });
});
describe('detail observations', () => {
  it('forwards host observations to the availability bar', () => {
    render(DetailPane, {
      model,
      seeders: 7,
      parts: [2, 0, null],
      oninstall: vi.fn(),
    });
    expect(screen.getByText('7 reported seeders')).toBeVisible();
    expect(screen.getByRole('img')).toHaveAccessibleName(
      'Part 1: 2 reported seeders; Part 2: No known seeders; Part 3: Availability unknown',
    );
  });
  it.each([null, { display_name: null, kind: 'mirror' as const }])(
    'falls back to the namespace with publisher %j',
    (publisher) => {
      render(DetailPane, {
        model: { ...model, publisher },
        oninstall: vi.fn(),
      });
      expect(
        screen.getByText('Publisher').nextElementSibling,
      ).toHaveTextContent(/^huihui-ai(?:\s*mirror)?$/);
    },
  );
});
describe('InstalledRow', () => {
  it('shows installation details and delegates sharing without changing props', async () => {
    const installed = {
      id: model.id,
      manifest: model.entry.manifest,
      path: '/models/huihui-ai/Qwen3/1.0',
      managed: true,
    };
    const ontoggleshare = vi.fn();
    const view = render(InstalledRow, {
      model: installed,
      status: 'Ready',
      shared: false,
      ontoggleshare,
    });
    expect(screen.getByRole('article')).toHaveAccessibleName(
      `Installed model ${installed.manifest.name}`,
    );
    expect(screen.getByText(installed.path)).toBeVisible();
    expect(screen.getByText('65.5 GB')).toBeVisible();
    expect(screen.getByText('Ready')).toBeVisible();
    const control = screen.getByRole('switch', {
      name: `Share ${installed.manifest.name}`,
    });
    await userEvent.click(control);
    expect(ontoggleshare).toHaveBeenCalledExactlyOnceWith(installed, true);
    expect(control).toHaveAttribute('aria-checked', 'false');
    await view.rerender({ shared: true });
    expect(control).toHaveAttribute('aria-checked', 'true');
    await view.rerender({ model: { ...installed, files: [] } });
    expect(screen.getByText('0 B')).toBeVisible();
  });
});
