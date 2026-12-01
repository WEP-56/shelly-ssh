#!/bin/bash
# comment, not $# or a#b
name="world $HOME ${x:-y} $(date +%s)"
echo 'single $not' "$name" `uname` $# a#b
greet() { echo "hi"; }
cat <<EOF2 | grep x
heredoc $name $(pwd)
EOF2
cat <<-'END'
	literal $no
	END
out="$(
  ls -la
)"
for i in 1 2; do echo $i; done
