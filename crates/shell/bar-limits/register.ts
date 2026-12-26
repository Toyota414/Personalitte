import type { Register } from 'claude-code'

// Written by {app}, which shows these numbers on its bar. After an answer Claude Code says how much
// of the plan is used; this passes on the percentages and when they start over, to one file on this
// computer. Your messages, your files and your account are not looked at.
// To take it away: "Off" next to Claude in the settings of {app}, or delete this folder.
const FILE = '{file}'

export const register: Register = on => {
  on('session.measure', async ($, e, next) => {
    if (e.changed.includes('rateLimits') && e.rateLimits.length > 0) {
      const seen = Math.floor((await $.clock.now()) / 1000)
      const windows = e.rateLimits.map(w => ({ kind: w.kind, used: w.percentUsed, resets_at: w.resetsAt ?? null }))

      await $.fs.write(FILE, JSON.stringify({ seen, windows }))
    }

    return next(e)
  })
}
