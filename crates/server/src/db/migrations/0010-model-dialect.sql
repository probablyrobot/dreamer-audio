-- How a model's text is to be read: nothing for ngspice's own reading,
-- `pspice` for a model that ngspice takes only with its PSpice
-- behaviour set (`ngbehavior=psa`), as its import found by running it.
ALTER TABLE model ADD COLUMN dialect TEXT NOT NULL DEFAULT '';
