<template>
  <div :class="{ a: b }" @click="go(1)">{{ msg }}</div>
</template>
<script setup lang="ts">
const msg: string = 'hi'
</script>
<style scoped>
.a { color: red; }
</style>
