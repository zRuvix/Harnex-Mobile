/** What agents write, as they mean it. Never HTML: what is not known here stays as it was written. */
import { memo, useState, type ReactNode } from 'react'
import { Icon } from '../icons'
import { native } from '../native'

export const plain = (text: string) => text.replace(/```\w*\n?|\*\*|__|`|^#+ |^[-*] /gm, '').replace(/\[([^\]]+)\]\([^)]*\)/g, '$1').replace(/\s+/g, ' ').trim()

const INLINE = /(`[^`\n]+`)|\*\*([^\n]+?)\*\*|(?<![\w*])\*([^*\s][^*\n]*)\*(?!\w)|~~([^~\n]+)~~|\[([^\]\n]+)\]\((https?:\/\/[^\s)]+)\)|(https?:\/\/[^\s<>)"'`]+[^\s<>)"'`.,;:!?])/g
const Away = ({ to, children }: { to: string; children: ReactNode }) => <a href={to} onClick={(event) => { event.preventDefault(); native.browse(to) }}>{children}</a>
function inline(text: string): ReactNode[] {
  const all: ReactNode[] = []
  let from = 0
  for (const found of text.matchAll(INLINE)) {
    const at = found.index
    if (at > from) all.push(text.slice(from, at))
    const [whole, code, bold, slanted, gone, name, link, bare] = found
    all.push(code ? <code key={at}>{code.slice(1, -1)}</code> : bold ? <strong key={at}>{inline(bold)}</strong> : slanted ? <em key={at}>{inline(slanted)}</em> : gone ? <s key={at}>{gone}</s> : <Away key={at} to={link ?? bare}>{name ?? bare}</Away>)
    from = at + whole.length
  }
  if (from < text.length) all.push(text.slice(from))
  return all
}

type Point = { text: string; check?: boolean; under: Block[] }
type Block = { kind: 'code'; language: string; text: string } | { kind: 'head'; level: number; text: string } | { kind: 'text' | 'quote'; text: string } | { kind: 'line' } | { kind: 'list'; ordered: boolean; start: number; points: Point[] } | { kind: 'table'; rows: string[][] }
const cells = (line: string) => line.trim().replace(/^\||\|$/g, '').split(/(?<!\\)\|/).map((cell) => cell.trim().replace(/\\\|/g, '|'))
function blocksOf(lines: string[]): Block[] {
  const blocks: Block[] = []
  for (let i = 0; i < lines.length;) {
    const line = lines[i]
    const fence = line.match(/^(\s*)(```+|~~~+)\s*([\w+#.-]*)/)
    if (fence) {
      const code: string[] = []
      for (i++; i < lines.length && !lines[i].trimStart().startsWith(fence[2]); i++) code.push(lines[i].startsWith(fence[1]) ? lines[i].slice(fence[1].length) : lines[i])
      i++
      blocks.push({ kind: 'code', language: fence[3], text: code.join('\n') })
      continue
    }
    const point = line.match(/^(\s*)(?:[-*+]|(\d+)[.)])\s+(.*)/)
    if (point) {
      const inset = point[1].length, ordered = point[2] !== undefined, points: Point[] = []
      const start = Number(point[2] ?? 1)
      while (i < lines.length) {
        const next = lines[i].match(/^(\s*)(?:[-*+]|(\d+)[.)])\s+(.*)/)
        if (!next || next[1].length !== inset || (next[2] !== undefined) !== ordered) break
        const check = next[3].match(/^\[([ xX])\]\s+(.*)/)
        const under: string[] = []
        // Everything further in belongs to this point, and so do lines right below it.
        for (i++; i < lines.length; i++) {
          if (!lines[i].trim()) { if (/^\s/.test(lines[i + 1] ?? '') && (lines[i + 1].match(/^\s*/)![0].length > inset)) { under.push(''); continue } break }
          if (lines[i].match(/^\s*/)![0].length <= inset) break
          under.push(lines[i])
        }
        while (i < lines.length && !lines[i].trim() && new RegExp(`^\\s{${inset}}(?:[-*+]|\\d+[.)])\\s`).test(lines[i + 1] ?? '')) i++
        points.push({ text: check ? check[2] : next[3], check: check ? check[1] !== ' ' : undefined, under: blocksOf(under.map((each) => each.slice(Math.min(each.match(/^\s*/)![0].length, inset + 2)))) })
      }
      blocks.push({ kind: 'list', ordered, start, points })
      continue
    }
    if (!line.trim()) { i++; continue }
    if (line.includes('|') && /^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/.test(lines[i + 1] ?? '') && lines[i + 1].includes('-')) {
      const rows = [cells(line)]
      for (i += 2; i < lines.length && lines[i].includes('|'); i++) rows.push(cells(lines[i]))
      blocks.push({ kind: 'table', rows })
      continue
    }
    const head = line.match(/^(#{1,6})\s+(.*)/)
    if (head) { blocks.push({ kind: 'head', level: head[1].length, text: head[2] }); i++; continue }
    if (/^\s*([-*_])(\s*\1){2,}\s*$/.test(line)) { blocks.push({ kind: 'line' }); i++; continue }
    const quote = line.startsWith('>')
    const last = blocks.at(-1), text = quote ? line.replace(/^>\s?/, '') : line
    if (last && last.kind === (quote ? 'quote' : 'text') && lines[i - 1]?.trim()) (last as { text: string }).text += `\n${text}`
    else blocks.push({ kind: quote ? 'quote' : 'text', text })
    i++
  }
  return blocks
}

const draw = (block: Block, i: number): ReactNode => {
  switch (block.kind) {
    case 'code': return <div key={i} className="words-code"><header><span>{block.language || 'Text'}</span><Copy text={block.text} /></header><pre><code>{block.text}</code></pre></div>
    case 'head': return block.level < 3 ? <h3 key={i}>{inline(block.text)}</h3> : <h4 key={i}>{inline(block.text)}</h4>
    case 'quote': return <blockquote key={i}><p>{inline(block.text)}</p></blockquote>
    case 'line': return <hr key={i} />
    case 'table': return <div key={i} className="table" tabIndex={0} role="group" aria-label="Table"><table><thead><tr>{block.rows[0].map((cell, j) => <th key={j}>{inline(cell)}</th>)}</tr></thead><tbody>{block.rows.slice(1).map((row, j) => <tr key={j}>{row.map((cell, k) => <td key={k}>{inline(cell)}</td>)}</tr>)}</tbody></table></div>
    case 'list': { const points = block.points.map((point, j) => <li key={j} data-check={point.check}>{point.check !== undefined && (point.check ? '☑ ' : '☐ ')}{inline(point.text)}{point.under.length > 0 && <div className="words">{point.under.map(draw)}</div>}</li>); return block.ordered ? <ol key={i} start={block.start}>{points}</ol> : <ul key={i}>{points}</ul> }
    default: return <p key={i}>{inline(block.text)}</p>
  }
}
export const Words = memo(function Words({ text }: { text: string }) { return <div className="words select">{blocksOf(text.replace(/\r/g, '').split('\n')).map(draw)}</div> })

export function Copy({ text, label = 'Copy' }: { text: string; label?: string }) {
  const [done, setDone] = useState(false)
  return <button type="button" className="copy" onClick={() => { native.copy(text); native.buzz('tick'); setDone(true); setTimeout(() => setDone(false), 1400) }}><Icon name={done ? 'check' : 'copy'} size={16} />{done ? 'Copied' : label}</button>
}
/** Lines that start with a plus, a minus, a space or an at. */
export const Diff = memo(function Diff({ lines, most = 600 }: { lines: string[]; most?: number }) {
  return <div className="diff"><div>{lines.slice(0, most).map((line, i) => <p key={i} data-k={line[0]}>{line[0] === '@' ? line.replace(/^@+/, '').trim() || '···' : line || ' '}</p>)}{lines.length > most && <p data-k="@">and {lines.length - most} lines more</p>}</div></div>
})
