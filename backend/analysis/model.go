package analysis

import "rallycut/backend/project"

// RallyBall S1617: 0.5 E16 + 0.5 E17 weight average, rallyball runs/cx-soup/e16e17.
// Digests of the exported Core ML FP16 package files.
const TrialName = "S1617"
const Model = project.DefaultModel
const WeightsSHA256 = "c4a08f8a71917e45a66dd71c728403b9a858486779fca4ba8ff537606fd9e8d9"

// SourceWeightsSHA256 is the PyTorch checkpoint the Python path and the skill load;
// same weights as the Core ML package above. Keep in sync with vision/pretrained.py.
const SourceWeightsSHA256 = "7cd49a9fa2b7f1dc15ae390dc1066d41ab1481aa34d590cf54c74d8d1d3c48b8"
const ManifestSHA256 = "58116a9862e18b83b324b1a8ff39ef49bdad40c97b6cd7cf806daa90cc26c973"
const SpecSHA256 = "55c566ccd3a881db3136df5f6e2706ce13a49d77880571cd066aa6033e918234"
const Postprocess = "hotspots-v1+table-v2"
