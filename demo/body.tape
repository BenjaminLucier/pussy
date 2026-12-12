# What the dark and light tapes record: the same script through cat, then sh, then pussy.
# Run `just demo` from the repository root.

Set Shell "bash"
Set FontFamily "JetBrains Mono"
Set FontSize 18
Set Width 1200
Set Height 540
Set Padding 24
Set TypingSpeed 45ms
Set WindowBar Colorful

Hide
Type "export PS1='$ ' PATH=$PWD/target/release:$PATH && cd tests/attacks && clear"
Enter
Show

Type "cat install.sh"
Sleep 400ms
Enter
Sleep 2.5s

Type "sh install.sh   # it looked harmless"
Sleep 400ms
Enter
Sleep 3s

Type "pussy install.sh"
Sleep 400ms
Enter
Sleep 6s
