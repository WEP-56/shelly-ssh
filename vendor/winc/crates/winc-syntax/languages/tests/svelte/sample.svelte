<script>
  let count = 0;
</script>
<button on:click={() => count += {a: 1}.a} class="x">{count}</button>
{#if count > 1}<p>hi</p>{/if}
<style>
  button { color: red; }
</style>
