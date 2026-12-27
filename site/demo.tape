# The website's terminal recording. Regenerate with `site/record.sh`, which
# builds the binary and a made-up corpus first: never record a real ~/.claude.

Output site/demo.gif

Set Shell "bash"
Set FontSize 16
Set Width 1200
Set Height 640
Set Padding 20
Set Theme "Catppuccin Mocha"
Set TypingSpeed 60ms

Hide
Type "export PS1='$ ' PATH=$PWD/target/release:$PATH CLAUDE_HOME=/tmp/cs-demo && clear"
Enter
Show

Type "cs 'rate limit'"
Sleep 400ms
Enter
Sleep 2.5s

# Typing re-runs the search instead of filtering what arrived.
Ctrl+U
Type@90ms "webhook"
Sleep 2s
Ctrl+U
Type@90ms "rate limit"
Sleep 1.5s

# Only what you typed, then add tool calls too.
Alt+R
Sleep 1.8s
Alt+R
Alt+R
Sleep 600ms
Alt+T
Sleep 2s
Alt+C
Sleep 800ms

Down
Down
Sleep 1.2s
Escape
Sleep 400ms

Type "cs history 'rate limit'"
Enter
Sleep 3s
Type "clear && cs files ratelimit.ts"
Enter
Sleep 3s
