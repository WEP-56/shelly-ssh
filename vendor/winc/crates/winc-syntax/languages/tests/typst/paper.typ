// A Typst document
#let title = "Paper"
#set text(size: 11pt, font: "New Computer Modern")
= Introduction
This is *strong* and _emphasis_ with $x^2 + y^2 = r^2$ and a label <intro>.
#figure(
  table(columns: (1fr, auto), [*A*], [$a$: edge]),
  caption: [Results],
) <tab>
See @tab and #link("https://typst.app")[the site].
#if x > 0 { "positive" } else [non-positive]
