/** Code, to read and to change. */
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands'
import { HighlightStyle, bracketMatching, indentOnInput, syntaxHighlighting } from '@codemirror/language'
import { languages } from '@codemirror/language-data'
import { highlightSelectionMatches, search, searchKeymap } from '@codemirror/search'
import { Compartment, EditorState } from '@codemirror/state'
import { EditorView, drawSelection, highlightActiveLine, keymap, lineNumbers } from '@codemirror/view'
import { tags as t } from '@lezer/highlight'
import { useEffect, useRef } from 'react'

const colors = HighlightStyle.define([
  { tag: [t.keyword, t.modifier, t.operatorKeyword, t.controlKeyword], color: '#c9a2ff' }, { tag: [t.string, t.special(t.string), t.regexp], color: '#9be3a8' }, { tag: [t.number, t.bool, t.null, t.atom], color: '#ffb27d' },
  { tag: [t.comment, t.meta], color: '#8a8a8a' }, { tag: [t.function(t.variableName), t.function(t.propertyName), t.definition(t.function(t.variableName))], color: '#8ecbff' }, { tag: [t.typeName, t.className, t.namespace], color: '#ffd97a' },
  { tag: [t.propertyName, t.attributeName], color: '#b9dcff' }, { tag: [t.tagName, t.angleBracket], color: '#ff9fb0' }, { tag: t.heading, fontWeight: '700' }, { tag: t.link, textDecoration: 'underline' }, { tag: t.invalid, color: '#ff8d81' },
])
const look = EditorView.theme({
  '&': { color: '#e8e8e8', backgroundColor: '#000' }, '.cm-content': { caretColor: '#fff', padding: '8px 0 40vh' }, '.cm-cursor': { borderLeftColor: '#fff', borderLeftWidth: '2px' }, '.cm-line': { padding: '0 14px 0 8px' },
  '&.cm-focused .cm-selectionBackground, .cm-selectionBackground': { backgroundColor: '#3d3d3d !important' }, '.cm-gutters': { color: '#6f6f6f', backgroundColor: '#000', border: 'none' }, '.cm-lineNumbers .cm-gutterElement': { padding: '0 6px 0 12px', minWidth: '34px' }, '.cm-activeLine': { backgroundColor: '#141414' },
  '.cm-panels': { color: '#fff', backgroundColor: '#1b1b1b' }, '.cm-searchMatch': { backgroundColor: '#5c5316' }, '.cm-matchingBracket': { backgroundColor: '#3d3d3d', outline: 'none' },
}, { dark: true })

export default function Editor({ path, text, edit, onChange }: { path: string; text: string; edit: boolean; onChange: (text: string) => void }) {
  const box = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const speaks = new Compartment()
    const view = new EditorView({ parent: box.current!, state: EditorState.create({ doc: text, extensions: [
      lineNumbers(), look, syntaxHighlighting(colors), speaks.of([]), EditorState.readOnly.of(!edit), EditorView.editable.of(edit), search({ top: true }), highlightSelectionMatches(), drawSelection(),
      edit ? [history(), indentOnInput(), bracketMatching(), highlightActiveLine(), keymap.of([...defaultKeymap, ...historyKeymap, ...searchKeymap, indentWithTab]), EditorView.updateListener.of((update) => { if (update.docChanged) onChange(update.state.doc.toString()) })] : [],
      EditorView.contentAttributes.of({ 'aria-label': edit ? 'Text of the file' : 'Text of the file, to read', autocapitalize: 'off', autocorrect: 'off', spellcheck: 'false' }), EditorState.tabSize.of(2),
    ] }) })
    if (edit) view.focus()
    const name = path.split('/').pop()!
    const language = languages.find((each) => each.filename?.test(name) || each.extensions.includes(name.split('.').pop()!))
    if (language && text.length < 400_000) void language.load().then((support) => view.dispatch({ effects: speaks.reconfigure(support) }))
    return () => view.destroy()
  }, [])
  return <div className="editor" ref={box} />
}
