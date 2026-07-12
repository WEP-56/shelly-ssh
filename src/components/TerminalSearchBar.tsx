import { useEffect, useRef } from 'react'
import { useI18n } from '../i18n'

interface TerminalSearchBarProps {
  open: boolean
  value: string
  onChange: (value: string) => void
  onPrevious: () => void
  onNext: () => void
  onClose: () => void
}

export function TerminalSearchBar({ open, value, onChange, onPrevious, onNext, onClose }: TerminalSearchBarProps) {
  const { t } = useI18n()
  const inputRef = useRef<HTMLInputElement>(null)

  useEffect(() => {
    if (!open) return
    requestAnimationFrame(() => {
      inputRef.current?.focus()
      inputRef.current?.select()
    })
  }, [open])

  if (!open) return null

  return (
    <div style={styles.root} onMouseDown={event => event.stopPropagation()}>
      <input
        ref={inputRef}
        value={value}
        placeholder={t('terminal.searchPlaceholder')}
        style={styles.input}
        onChange={event => onChange(event.target.value)}
        onKeyDown={event => {
          if (event.key === 'Escape') {
            event.preventDefault()
            onClose()
          } else if (event.key === 'Enter') {
            event.preventDefault()
            if (event.shiftKey) onPrevious()
            else onNext()
          }
        }}
      />
      <button style={styles.button} onClick={onPrevious} title={t('terminal.searchPrevious')} aria-label={t('terminal.searchPrevious')}>
        <i className="ti ti-chevron-up" />
      </button>
      <button style={styles.button} onClick={onNext} title={t('terminal.searchNext')} aria-label={t('terminal.searchNext')}>
        <i className="ti ti-chevron-down" />
      </button>
      <button style={styles.button} onClick={onClose} title={t('terminal.searchClose')} aria-label={t('terminal.searchClose')}>
        <i className="ti ti-x" />
      </button>
    </div>
  )
}

const styles: Record<string, React.CSSProperties> = {
  root: { position:'absolute', top:8, right:10, zIndex:8, height:30, display:'flex', alignItems:'center', gap:2, padding:'2px 3px 2px 7px', border:'1px solid var(--b2)', borderRadius:4, background:'var(--c1)', boxShadow:'0 8px 24px rgba(0,0,0,0.24)' },
  input: { width:190, minWidth:0, height:24, border:'none', outline:'none', background:'transparent', color:'var(--t0)', fontSize:'var(--ui-font-sm)' },
  button: { width:24, height:24, padding:0, display:'grid', placeItems:'center', border:'none', borderRadius:3, background:'transparent', color:'var(--t1)', cursor:'pointer', fontSize:14 },
}
