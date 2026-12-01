package main

import "fmt"

// Point is a value.
type Point struct{ X, Y float64 }

func main() {
	raw := `C:\path` + "tab\t" + 'x'
	fmt.Println(raw, 0x1F, 1.5e3, Point{1, 2})
}
