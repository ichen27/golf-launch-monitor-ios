// Arc Lab owns validation and compilation of every equipment property.
// Dimple only routes a declared equipment ID to the matching delivery.
export function equipmentStudy(engine, profile) {
  if (!profile || !Object.hasOwn(profile, 'setups')) return undefined
  const setups = engine.checkSetups(profile).map(setup => {
    const { id, club } = setup
    const study = engine.setupStudy(setup)
    const { impact, setupClub, ...flight } = study
    return { id, club, study, flight }
  })
  return (setupId, club) => {
    // A launch without a club can only be inferred from a singleton registry.
    const matches = setups.filter(s =>
      (setupId === undefined || setupId === s.id) && (club === undefined || club === s.club))
    if (matches.length !== 1)
      throw RangeError('Expected one matching equipment setup. Supply a valid setupId for this club.')
    return matches[0]
  }
}
