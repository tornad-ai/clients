<script lang="ts">
  import ModelRow from '../src/lib/ModelRow.svelte';
  import type { SearchHit } from '../src';
  let {
    model,
    onselect,
    oninstall,
    installed = false,
  }: {
    model: SearchHit;
    onselect: (model: SearchHit) => void;
    oninstall: (model: SearchHit) => void;
    installed?: boolean;
  } = $props();
</script>

<table>
  <tbody><ModelRow {model} {onselect} {oninstall} {installed} /></tbody>
</table>
