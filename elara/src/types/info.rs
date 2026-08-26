use core::mem::size_of;
use core::ptr::{NonNull, null_mut};

use crate::gc::GcAllocator;
use crate::value::{
    GcHeader, ObjEnum, ObjEnumType, ObjString, ObjStruct, ObjStructType, ObjTuple, ObjType, Value,
};

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeTag {
    Any,
    Nil,
    Bool,
    Int,
    Float,
    String,
    Array,
    Table,
    Function,
    Fiber,
    Userdata,
    Struct,
    Enum,
    Tuple,
}

impl TypeTag {
    #[must_use]
    pub const fn builtin_name(self) -> Option<&'static str> {
        match self {
            Self::Any => Some("any"),
            Self::Nil => Some("nil"),
            Self::Bool => Some("bool"),
            Self::Int => Some("int"),
            Self::Float => Some("float"),
            Self::String => Some("string"),
            Self::Array => Some("array"),
            Self::Table => Some("table"),
            Self::Function => Some("function"),
            Self::Fiber => Some("fiber"),
            Self::Userdata => Some("userdata"),
            Self::Struct | Self::Enum | Self::Tuple => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeRef {
    pub tag: TypeTag,
    pub optional: bool,
    pub struct_type: *mut ObjStructType,
    pub enum_type: *mut ObjEnumType,
    pub tuple_elements: Vec<TypeRef>,
}

impl TypeRef {
    #[must_use]
    pub fn builtin(tag: TypeTag) -> Self {
        Self {
            tag,
            optional: false,
            struct_type: null_mut(),
            enum_type: null_mut(),
            tuple_elements: Vec::new(),
        }
    }

    #[must_use]
    pub fn any() -> Self {
        Self::builtin(TypeTag::Any)
    }

    #[must_use]
    pub fn nil() -> Self {
        Self::builtin(TypeTag::Nil)
    }

    #[must_use]
    pub fn struct_ref(struct_type: *mut ObjStructType) -> Self {
        Self {
            tag: TypeTag::Struct,
            optional: false,
            struct_type,
            enum_type: null_mut(),
            tuple_elements: Vec::new(),
        }
    }

    #[must_use]
    pub fn enum_ref(enum_type: *mut ObjEnumType) -> Self {
        Self {
            tag: TypeTag::Enum,
            optional: false,
            struct_type: null_mut(),
            enum_type,
            tuple_elements: Vec::new(),
        }
    }

    #[must_use]
    pub fn tuple(elements: Vec<TypeRef>) -> Self {
        Self {
            tag: TypeTag::Tuple,
            optional: false,
            struct_type: null_mut(),
            enum_type: null_mut(),
            tuple_elements: elements,
        }
    }

    #[must_use]
    pub fn optional(mut self) -> Self {
        self.optional = self.tag != TypeTag::Any;
        self
    }

    #[must_use]
    pub fn render(&self) -> String {
        render_type(self)
    }
}

#[must_use]
pub fn render_type(ty: &TypeRef) -> String {
    let mut rendered = match ty.tag {
        TypeTag::Any
        | TypeTag::Nil
        | TypeTag::Bool
        | TypeTag::Int
        | TypeTag::Float
        | TypeTag::String
        | TypeTag::Array
        | TypeTag::Table
        | TypeTag::Function
        | TypeTag::Fiber
        | TypeTag::Userdata => ty.tag.builtin_name().unwrap_or("any").to_string(),
        TypeTag::Struct => type_name(ty.struct_type, "struct"),
        TypeTag::Enum => enum_type_name(ty.enum_type, "enum"),
        TypeTag::Tuple => {
            if ty.tuple_elements.is_empty() {
                "()".to_string()
            } else if ty.tuple_elements.len() == 1 {
                format!("({},)", render_type(&ty.tuple_elements[0]))
            } else {
                let elements: Vec<String> = ty.tuple_elements.iter().map(render_type).collect();
                format!("({})", elements.join(", "))
            }
        }
    };
    if ty.optional && ty.tag != TypeTag::Any {
        rendered.push('?');
    }
    rendered
}

#[must_use]
pub fn check_type(value: Value, ty: &TypeRef) -> bool {
    if ty.optional && value.is_nil() {
        return true;
    }

    match ty.tag {
        TypeTag::Any => true,
        TypeTag::Nil => value.is_nil(),
        TypeTag::Bool => value.is_bool(),
        TypeTag::Int => value.is_int(),
        TypeTag::Float => value.is_float(),
        TypeTag::String => value.is_obj_type(ObjType::String),
        TypeTag::Array => value.is_obj_type(ObjType::Array),
        TypeTag::Table => value.is_obj_type(ObjType::Table),
        TypeTag::Function => {
            value.is_obj_type(ObjType::Closure) || value.is_obj_type(ObjType::NativeFn)
        }
        TypeTag::Fiber => value.is_obj_type(ObjType::Fiber),
        TypeTag::Userdata => value.is_obj_type(ObjType::Userdata),
        TypeTag::Struct => {
            if !value.is_obj_type(ObjType::Struct) || ty.struct_type.is_null() {
                return false;
            }
            // SAFETY: The value is tagged ObjType::Struct and points to a live
            // ObjStruct instance.
            unsafe { (*value.as_obj().cast::<ObjStruct>()).ty == ty.struct_type }
        }
        TypeTag::Enum => {
            if !value.is_obj_type(ObjType::Enum) || ty.enum_type.is_null() {
                return false;
            }
            // SAFETY: The value is tagged ObjType::Enum and points to a live
            // ObjEnum instance.
            unsafe { (*value.as_obj().cast::<ObjEnum>()).ty == ty.enum_type }
        }
        TypeTag::Tuple => {
            if !value.is_obj_type(ObjType::Tuple) {
                return false;
            }
            // SAFETY: The value is tagged ObjType::Tuple and points to a live
            // ObjTuple instance.
            unsafe {
                let values = (*value.as_obj().cast::<ObjTuple>()).values();
                values.len() == ty.tuple_elements.len()
                    && values
                        .iter()
                        .zip(&ty.tuple_elements)
                        .all(|(value, expected)| check_type(*value, expected))
            }
        }
    }
}

#[repr(C, align(8))]
pub struct ObjTypeInfo {
    pub header: GcHeader,
    pub tag: TypeTag,
    pub optional: u8,
    pub reserved: [u8; 6],
    pub struct_type: *mut ObjStructType,
    pub enum_type: *mut ObjEnumType,
    pub tuple_elements: *mut *mut ObjTypeInfo,
    pub tuple_arity: u32,
    pub reserved2: u32,
}

impl ObjTypeInfo {
    pub fn from_type_ref(
        alloc: &mut GcAllocator,
        all_objects: &mut *mut GcHeader,
        gc_color: u8,
        ty: &TypeRef,
    ) -> Option<NonNull<Self>> {
        let arity = u32::try_from(ty.tuple_elements.len()).ok()?;
        let mut child_array: *mut *mut ObjTypeInfo = null_mut();
        let mut child_bytes = 0usize;

        if ty.tag == TypeTag::Tuple && arity > 0 {
            child_bytes = (arity as usize).checked_mul(size_of::<*mut ObjTypeInfo>())?;
            let raw = alloc.alloc_bytes(child_bytes)?;
            let array = raw.as_ptr().cast::<*mut ObjTypeInfo>();
            // SAFETY: `array` has space for `arity` pointer slots.
            unsafe {
                for index in 0..arity as usize {
                    array.add(index).write(null_mut());
                }
            }
            for (index, element) in ty.tuple_elements.iter().enumerate() {
                let Some(child) = Self::from_type_ref(alloc, all_objects, gc_color, element) else {
                    // SAFETY: `array` was allocated with `child_bytes` above.
                    unsafe { alloc.free_bytes(array.cast::<u8>(), child_bytes) };
                    return None;
                };
                // SAFETY: `index < arity` within the allocated pointer array.
                unsafe { array.add(index).write(child.as_ptr()) };
            }
            child_array = array;
        }

        let Some(raw) = alloc.alloc_bytes(size_of::<Self>()) else {
            if !child_array.is_null() {
                // SAFETY: `child_array` was allocated with `child_bytes` above.
                unsafe { alloc.free_bytes(child_array.cast::<u8>(), child_bytes) };
            }
            return None;
        };
        let ptr = raw.as_ptr().cast::<Self>();
        // SAFETY: `raw` is an aligned allocation of `size_of::<Self>()` bytes.
        unsafe {
            ptr.write(Self {
                header: GcHeader::new(ObjType::TypeInfo, gc_color),
                tag: ty.tag,
                optional: u8::from(ty.optional),
                reserved: [0; 6],
                struct_type: ty.struct_type,
                enum_type: ty.enum_type,
                tuple_elements: child_array,
                tuple_arity: arity,
                reserved2: 0,
            });
            (*ptr).header.next = *all_objects;
            *all_objects = ptr.cast::<GcHeader>();
            Some(NonNull::new_unchecked(ptr))
        }
    }

    #[must_use]
    pub fn to_type_ref(&self) -> TypeRef {
        let mut tuple_elements = Vec::new();
        if self.tag == TypeTag::Tuple && self.tuple_arity > 0 && !self.tuple_elements.is_null() {
            for index in 0..self.tuple_arity as usize {
                // SAFETY: `index < tuple_arity` and `tuple_elements` is a
                // valid pointer array of child descriptors.
                let child = unsafe { *self.tuple_elements.add(index) };
                if !child.is_null() {
                    // SAFETY: Child descriptors are live ObjTypeInfo objects.
                    tuple_elements.push(unsafe { (*child).to_type_ref() });
                }
            }
        }
        TypeRef {
            tag: self.tag,
            optional: self.optional != 0 && self.tag != TypeTag::Any,
            struct_type: self.struct_type,
            enum_type: self.enum_type,
            tuple_elements,
        }
    }

    #[must_use]
    pub fn matches(&self, value: Value) -> bool {
        check_type(value, &self.to_type_ref())
    }

    #[must_use]
    pub fn render(&self) -> String {
        render_type(&self.to_type_ref())
    }
}

fn type_name(struct_type: *mut ObjStructType, fallback: &str) -> String {
    if struct_type.is_null() {
        return fallback.to_string();
    }
    // SAFETY: A non-null struct descriptor holds an optional ObjString name.
    let name = unsafe { (*struct_type).name };
    string_name(name, fallback)
}

fn enum_type_name(enum_type: *mut ObjEnumType, fallback: &str) -> String {
    if enum_type.is_null() {
        return fallback.to_string();
    }
    // SAFETY: A non-null enum descriptor holds an optional ObjString name.
    let name = unsafe { (*enum_type).name };
    string_name(name, fallback)
}

fn string_name(name: *mut ObjString, fallback: &str) -> String {
    if name.is_null() {
        return fallback.to_string();
    }
    // SAFETY: A non-null type name points to a live ObjString.
    let bytes = unsafe { (*name).as_bytes() };
    String::from_utf8_lossy(bytes).into_owned()
}
