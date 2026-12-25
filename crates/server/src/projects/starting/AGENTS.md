# Instructions for agents

This is a dreamer-audio projects repository: analog circuits, one folder per project under `projects/`. See `README.md` for what is where.

- Change circuits through `daudio`, not by editing `circuit.json` by hand, so the workbench's panes follow and the file stays valid.
- This repository holds no code. Do not add scripts or programs to it.
- Never commit or push unless the user asks. No AI attribution in commit messages.
- `.cache/` can be deleted at any time; never put anything there that cannot be made again.

## Working on a circuit

Read before changing, and change with commands. They act on the selected project, or on `--project PATH`.

```sh
daudio circuit read              # the whole circuit: components by stage, nets, controls
daudio circuit read Q1           # one component, or one net, in full
daudio circuit kinds             # the kinds of component and their pins

daudio circuit add R3 resistor 10k 1=vcc 2=out --stage gain
daudio circuit set R3 value 22k
daudio circuit connect out R3.2 C2.1
daudio circuit control RV1 0.7
daudio circuit remove R3
daudio circuit apply changes.json   # several as one, all or none
daudio circuit undo
```

`daudio circuit --help` lists the rest: stages, ports, probes, renaming a net, placing, wires. Each command says what it did and lists any `problem:` the circuit now has; a command that cannot be carried out changes nothing and says why. `daudio show Q1` brings a part into view on the canvas for the user.
