crate::catalog_id!(
    /// A person's identity. Membership comes from the NPC catalog;
    /// the constants here are only the people Rust mechanics single out.
    #[cfg_attr(feature = "bevy", derive(bevy_ecs::component::Component))]
    NpcId
);

#[expect(
    non_upper_case_globals,
    reason = "Story hooks are written as PascalCase constants matching the catalog keys."
)]
impl NpcId {
    pub const Sella: Self = Self::new("sella");
    pub const Orren: Self = Self::new("orren");
    pub const Nemi: Self = Self::new("nemi");
    pub const Isera: Self = Self::new("isera");
    pub const Vey: Self = Self::new("vey");
    pub const Tovan: Self = Self::new("tovan");
    pub const Orla: Self = Self::new("orla");
    pub const Auditor: Self = Self::new("auditor");
    pub const Innkeeper: Self = Self::new("innkeeper");
    pub const Ilo: Self = Self::new("ilo");
    #[cfg(any(test, feature = "test-support"))]
    pub const Aumer: Self = Self::new("aumer");
    #[cfg(any(test, feature = "test-support"))]
    pub const Ysolde: Self = Self::new("ysolde");
    #[cfg(any(test, feature = "test-support"))]
    pub const Brannoc: Self = Self::new("brannoc");
    #[cfg(any(test, feature = "test-support"))]
    pub const Cael: Self = Self::new("cael");
    #[cfg(any(test, feature = "test-support"))]
    pub const Maren: Self = Self::new("maren");
    #[cfg(any(test, feature = "test-support"))]
    pub const Hollis: Self = Self::new("hollis");
    #[cfg(any(test, feature = "test-support"))]
    pub const Pim: Self = Self::new("pim");

    /// The traveling caravan's speakers.
    pub const CARAVAN: [Self; 4] = [Self::Isera, Self::Vey, Self::Tovan, Self::Orla];
}
