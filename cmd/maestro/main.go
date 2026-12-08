// Command maestro is a terminal command center for coding agents.
package main

import (
	"os"

	"maestro/internal/cli"
)

func main() {
	os.Exit(cli.Main(os.Args[1:], os.Stdin, os.Stdout, os.Stderr, os.Getenv))
}
