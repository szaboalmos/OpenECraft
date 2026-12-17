- **STEP surfaces of linear extrusion:** STEP files with a `SURFACE_OF_LINEAR_EXTRUSION`
  (written by Pro/ENGINEER, e.g. the 3D model of Schneider Electric's TeSys VARIO VCF4)
  are imported again: the surface becomes the plane, elliptic cylinder or spline surface
  it is, and elliptic edges are read too. A face whose surface still cannot be read is
  left out with a warning in the import message instead of failing the whole file.
