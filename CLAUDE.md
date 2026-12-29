# Word Pirates

Read `STYLE.md` before changing code, and follow it. If the code you're about to change doesn't, reshape it first in
a separate commit. `RULES.md` has the rules of the game. `DEVELOPMENT.md` has a map of the code, and how to run the
tests. `README.md` is only a pitch for players: why to play this and not Merriam-Webster's Pilfer.

## Style review

Before you open a pull request that changes code, and again before you ask for a merge if you've added code since, have
someone who didn't write it check the style. This project's owner asks for this subagent every time.

1. Commit your work, then start the `style-reviewer` agent. Give it the path of the checkout and the base and head to
   compare, and nothing else. Don't explain or defend the change: it should see what a new reader sees. If that agent
   type isn't available, start a general one and tell it to follow `.claude/agents/style-reviewer.md`.
2. Fix what it finds. If you think a finding is wrong, leave the code and say why in the pull request. Don't rewrite
   commits that are already pushed; say there what should have been separate.
3. If the fixes changed more than a few lines, run it once more with a new agent. Stop after that second round.
4. End the pull request's description with a "Style review" section: what was found and fixed, and each finding you
   left, with the reason. If there was nothing, say so in one line.
