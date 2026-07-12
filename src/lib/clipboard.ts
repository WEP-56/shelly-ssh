import { invoke } from '@tauri-apps/api/core'

export async function readClipboardText(): Promise<string> {
  try {
    return await invoke<string>('clipboard_read')
  } catch (nativeError) {
    if (!navigator.clipboard?.readText) throw nativeError
    return navigator.clipboard.readText()
  }
}

export async function writeClipboardText(text: string): Promise<void> {
  try {
    await invoke('clipboard_write', { text })
  } catch (nativeError) {
    if (!navigator.clipboard?.writeText) throw nativeError
    await navigator.clipboard.writeText(text)
  }
}
