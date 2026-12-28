/** What came with which version, for the page that updates the server. The newest first. */
export const NEW: { version: string; what: [string, string][] }[] = [
  { version: '1.3.0', what: [
    ['One place for the model', 'The button where you write. In a running chat too, also while it works'],
    ['Chats by project', 'A dropdown with every project and how many chats it has'],
    ['Clearer pages', 'What is about the server is under Server, and nothing is lost when you go back'],
  ] },
  { version: '1.2.0', what: [
    ['Files in a message', 'Any kind, for every agent. They go on by themselves after the line broke'],
    ['Skills and new chat', 'Right behind the plus where you write'],
    ['A new opening', 'Your logo draws itself and opens into the app'],
  ] },
  { version: '1.1.0', what: [
    ['21 agents', 'Claude Code, Codex, OpenCode and more, with your own plan, a key or your endpoint'],
    ['Browser', 'It runs on your server, and you move it from here'],
    ['Chats without a project', 'Just talk, and choose a project when you need one'],
    ['Usage and plans', 'For every agent that tells how much is left'],
    ['Queue and scheduled tasks', 'Tasks one after the other, or at set times'],
    ['Alerts', 'A full disk, no memory left, or something that crashed'],
    ['Safer updates', 'A new version has to work before the old one goes'],
  ] },
]
