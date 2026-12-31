"""A declared study changes only the impulse law on the club path."""

import hashlib
import json
import os
import subprocess
import unittest
from importlib.util import find_spec
from pathlib import Path
from tempfile import TemporaryDirectory

from vision.trackman_replay import bake, forward


def example():
    return dict(
        shot=1,
        source=1,
        row=1,
        reason=None,
        club="7 Iron",
        launch=dict(speed=100, loft=22, direction=0, spin=6000, axis=0),
        delivery=dict(
            club="7 Iron",
            clubSpeed=72,
            attack=-3,
            path=2,
            face=1,
            dynamicLoft=25,
            side=3,
            height=-2,
        ),
        target=dict(forward=133, right=3, peak=29, hang=5, descent=45),
        total=dict(forward=137, right=4),
    )


def synthetic():
    point = dict(
        stiffnessScale=1,
        frictionScale=1,
        restitutionScale=1,
        pressureToeM=0,
        pressureUpM=0,
        shearCoupling=0,
    )
    head = dict(
        depthM=0.01,
        centerToeM=0,
        centerUpM=0,
        inertiaKgM2=[0.00035, 0.00025, 0.00023],
        normalResponse=dict(restitution=0.8, ratePerMps=0),
        strike=dict(tangent=dict(toe=0, up=0, upPerMm=0)),
        faceMap=dict(sideMm=[-30, 30], heightMm=[-15, 15], nodes=[[point, point]] * 2),
    )
    study = {"impact": {"byClub": {"7 Iron": head}}}
    matrix = [[0] * 17 for _ in range(5)]
    matrix[0][0] = 0.05
    digest = hashlib.sha256(
        json.dumps(study, separators=(",", ":")).encode()
    ).hexdigest()
    response = dict(
        version="impact-response-v1",
        studyDigest=digest,
        byClub={"7 Iron": dict(referenceLoft=25, coefficients=matrix)},
    )
    return study, response


class ImpactResponseTests(unittest.TestCase):
    def test_profile_is_bound_to_a_known_head_and_cannot_read_outcomes(self):
        script = """
import {readFileSync} from 'node:fs'
import assert from 'node:assert/strict'
import {checkImpactResponse,impactResponse,terms} from './vision/impact_response.mjs'
const [study,file,d]=JSON.parse(readFileSync(0))
const valid=checkImpactResponse(study,file)
for(const other of [{},null,{...file,byClub:{}},{...file,secret:true},{...file,version:'v2'}])
  assert.throws(()=>checkImpactResponse(study,other))
assert.throws(()=>checkImpactResponse({...study,tee:{}},file))
assert.throws(()=>terms({...d,spin:3000},25))
assert.throws(()=>terms({...d,attack:Infinity},25))
const shifted={...d,path:d.path+2,face:d.face+2}
assert.deepEqual(terms(d,25),terms(shifted,25))
const model=valid[d.club]
for(const bad of [null,[],[0],Array(17).fill(Infinity),Array(17).fill(6)]) {
  const copy=structuredClone(file)
  copy.byClub[d.club].coefficients[0]=bad
  assert.throws(()=>checkImpactResponse(study,copy))
}
const cfg={delivery:d,faceMaterial:{normalResponse:{restitution:.8}},
  head:{tangent:{up:0,shearCoupling:0},facePatch:{pressureUpM:0,pressureToeM:0}}}
const saved=structuredClone(cfg)
for(const row of model.coefficients)row[0]=2
const result=impactResponse(cfg,valid)
assert.deepEqual(cfg,saved)
assert(Math.abs(result.faceMaterial.normalResponse.restitution-.94)<1e-12)
assert.equal(result.head.tangent.up,.36)
assert.equal(result.head.facePatch.shearCoupling,.18)
assert.equal(result.head.facePatch.pressureToeM,.0012)
cfg.head.facePatch.pressureUpM=.003
assert.throws(()=>impactResponse(cfg,valid),/4 mm/)
"""
        subprocess.run(
            ["node", "--input-type=module", "-e", script],
            cwd=Path(__file__).resolve().parents[1],
            input=json.dumps([*synthetic(), example()["delivery"]]),
            text=True,
            check=True,
        )

    def test_requires_a_material_study(self):
        with TemporaryDirectory() as td:
            p = Path(td)
            with self.assertRaisesRegex(ValueError, "explicit golf study"):
                bake(
                    p / "release",
                    "arc",
                    p / "out",
                    [example()],
                    impact_response=p / "missing",
                )
            self.assertFalse((p / "out").exists())

    @unittest.skipUnless(os.getenv("ARC_MATERIAL_CHECKOUT"), "local Arc Lab")
    def test_contact_only_and_out_of_domain_delivery(self):
        arc = os.environ["ARC_MATERIAL_CHECKOUT"]
        study, response = synthetic()
        row = example()
        profile = dict(golfStudy=study)
        _, [(launch, club)] = forward(arc, [row], profile)
        alternate = dict(
            row,
            launch=dict(row["launch"], speed=55),
            delivery=dict(row["delivery"], dynamicLie=62, swingRadius=1.3),
        )
        outside = dict(row, delivery=dict(row["delivery"], height=40))
        _, [(same, changed), (_, other), (_, skipped)] = forward(
            arc, [row, alternate, outside], dict(profile, impactResponse=response)
        )
        self.assertEqual(launch, same)
        self.assertEqual(changed, other)
        self.assertGreater(changed["launch"]["speed"], club["launch"]["speed"])
        self.assertIsNone(skipped)
        response["byClub"]["7 Iron"]["coefficients"][0][0] = 0
        _, [zero] = forward(arc, [row], dict(profile, impactResponse=response))
        self.assertEqual(zero, (launch, club))

    @unittest.skipUnless(
        os.getenv("ARC_MATERIAL_CHECKOUT")
        and os.getenv("COUPLED_SCENES")
        and find_spec("pxr"),
        "local scene, OpenUSD and Arc Lab",
    )
    def test_review_identifies_both_inputs(self):
        with TemporaryDirectory() as td:
            p = Path(td)
            study, response = synthetic()
            for k, data in (("base", study), ("response", response)):
                (p / k).write_text(json.dumps(data))
            receipt = bake(
                os.environ["COUPLED_SCENES"],
                os.environ["ARC_MATERIAL_CHECKOUT"],
                p / "out",
                [example()],
                p / "base",
                impact_response=p / "response",
            )
            record = receipt["profile"]
            self.assertEqual(record["impact_response_version"], response["version"])
            for k, name in (("base", "sha256"), ("response", "impact_response_sha256")):
                self.assertEqual(
                    record[name], hashlib.sha256((p / k).read_bytes()).hexdigest()
                )
