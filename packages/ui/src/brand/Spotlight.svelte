<script lang="ts">
  type Action =
    { href: string; onopen?: never } | { onopen: () => void; href?: never };
  let {
    label,
    title,
    description,
    href,
    onopen,
  }: {
    label: string;
    title: string;
    description: string;
  } & Action = $props();
</script>

<section aria-label={label} class="spot">
  <div class="copy">
    <div class="pick">
      <svg
        width="17"
        height="17"
        viewBox="0 0 24 24"
        fill="#ec763d"
        aria-hidden="true"
      >
        {#each Array(10).keys() as i (i)}
          <rect
            x="10.25"
            width="3.5"
            height="12.5"
            rx=".8"
            transform={'rotate(' + i * 36 + ' 12 12)'}
          />
        {/each}
      </svg>{label}
    </div>
    <h2 {title}>{title}</h2>
    <p>{description}</p>
    {#snippet action()}
      View model
      <svg
        width="16"
        height="16"
        viewBox="0 0 24 24"
        aria-hidden="true"
        fill="none"
        stroke="currentColor"
        stroke-width="1.85"
        stroke-linecap="round"
        stroke-linejoin="round"><path d="M4 12h16m-7-7 7 7-7 7" /></svg
      >
    {/snippet}
    {#if href}
      <a {href}>{@render action()}</a>
    {:else}
      <button type="button" onclick={onopen}>{@render action()}</button>
    {/if}
  </div>
</section>

<style>
  .spot {
    --fog: #f6f5e8;
    --scene: url('./coast.svg');
    --sub: #405751;
    container-type: inline-size;
    position: relative;
    isolation: isolate;
    overflow: hidden;
    border-radius: 18px;
    background: var(--fog);
    color: #123734;
    text-align: left;
  }
  :global([data-theme='dark']) .spot {
    --fog: #1b363f;
    --scene: url('./coast.svg#night');
    --sub: #d7e5df;
    color: #fff9eb;
  }
  .copy {
    padding: 25px 32px 26px;
    width: 46%;
    box-sizing: border-box;
  }
  .copy::before,
  .copy::after {
    content: '';
    position: absolute;
    inset: 0;
    z-index: -1;
    pointer-events: none;
  }
  .copy::before {
    background: var(--scene) right center/cover no-repeat;
  }
  .copy::after {
    opacity: 0.085;
    mix-blend-mode: multiply;
    background: url('./paper.svg');
  }
  .pick {
    display: flex;
    align-items: center;
    gap: 7px;
    font: 600 13px/1.45 var(--tn-font);
  }
  h2,
  p {
    margin: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  h2 {
    color: inherit;
    font: 690 36px/1.16 var(--tn-font);
    letter-spacing: -0.051em;
    margin: 8px 0 3px;
    white-space: nowrap;
  }
  p {
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    color: var(--sub);
    font: 450 14.5px/1.45 var(--tn-font);
    overflow-wrap: anywhere;
  }
  a,
  button {
    display: inline-flex;
    width: fit-content;
    align-items: center;
    justify-content: center;
    gap: 12px;
    font: 610 13px/1.45 var(--tn-font);
    border-radius: var(--tn-radius-control);
    background: var(--tn-brand);
    color: var(--tn-on-brand);
    border: none;
    padding: 0 16px;
    margin-top: 19px;
    min-height: var(--tn-action);
    cursor: pointer;
    text-decoration: none;
  }
  a:hover,
  button:hover {
    background: var(--tn-hover);
    color: var(--tn-on-brand);
  }
  @container (max-width:970px) {
    .copy {
      padding: 21px 25px;
      width: 50%;
    }
    h2 {
      font-size: 32px;
    }
    .copy::before {
      right: -10%;
      background-image:
        linear-gradient(90deg, var(--fog) 16%, transparent 56%), var(--scene);
    }
  }
  @container (max-width:800px) {
    .copy {
      padding: 18px 22px;
      width: 55%;
    }
    .copy::before {
      right: -15%;
      background-image:
        linear-gradient(90deg, var(--fog) 18%, transparent 58%), var(--scene);
    }
    h2 {
      font-size: 29px;
    }
    p {
      font-size: 13px;
    }
    a,
    button {
      margin-top: 13px;
    }
  }
  @container (max-width:620px) {
    .copy {
      padding: 18px;
      width: 61%;
    }
    .copy::before {
      right: 0;
      background-position:
        center,
        right -95px center;
      background-image:
        linear-gradient(
          90deg,
          var(--fog) 8%,
          color-mix(in srgb, var(--fog) 94%, transparent) 39%,
          transparent 72%
        ),
        var(--scene);
    }
    h2 {
      font-size: clamp(22px, 7.5cqw, 27px);
      margin: 7px 0 4px;
    }
    p {
      font-size: 12.8px;
      line-height: 1.38;
    }
    .pick {
      font-size: 12px;
    }
    a,
    button {
      font-size: 12px;
      gap: 8px;
      min-height: 36px;
      padding: 0 12px;
    }
  }
</style>
