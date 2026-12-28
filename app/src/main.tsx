import '@fontsource-variable/onest'
import '@fontsource-variable/geist-mono'
import { Component, StrictMode, type ReactNode } from 'react'
import { createRoot } from 'react-dom/client'
import App from './App'
import './styles/app.css'
import './styles/chat.css'
import './styles/pages.css'

/** When something here breaks, a way on is shown instead of nothing. */
class Net extends Component<{ children: ReactNode }, { why: string }> {
  state = { why: '' }
  static getDerivedStateFromError = (why: Error) => ({ why: why.message || 'Unknown' })
  componentDidCatch(why: Error) { console.error(why) }
  render() {
    if (!this.state.why) return this.props.children
    return <div className="gate"><div className="none"><h2>Something in the app broke</h2><p>Your agents are not touched by it. {this.state.why}</p></div><div className="gate-keys"><button type="button" className="key key-main" data-wide onClick={() => location.reload()}>Open it again</button></div></div>
  }
}
createRoot(document.getElementById('root')!).render(<StrictMode><Net><App /></Net></StrictMode>)
